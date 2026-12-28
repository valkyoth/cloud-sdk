//! Optional single-pass public product metadata. The list is compiled in,
//! not selected using server responses, arguments, or files at run time.

use super::{Check, gate, probe::POLICY, source, source::Key};
use cloud_sdk::Method;
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme, StatusCode};
use cloud_sdk_sanitization::SecretBuffer;
use cloud_sdk_scaleway::{
    control::{
        CallError, ContractError, ControlClient, Intent, Operation, OperationInfo, Prepared,
        Record, RequestTimeouts,
        execute::{Decision, PermitTimestamp, PlanStorage, Risk, WallClockTimestamp},
    },
    endpoint::Destination,
    identity::{AccountScope, Locality},
};
use cloud_sdk_testkit::MockTransport;
use std::io::{IsTerminal, Write};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PINS: &str = include_str!("catalog/cases.tsv");
const CAP: usize = 31;
const PRIMARY: usize = 15;
// Only the typed HTTP successes rejected on 2026-12-28. Never infer a
// follow-up from runtime results or include the File Storage server error.
const RECHECK: [&str; 15] = [
    "instance/v1/Api/ListServersTypes",
    "instance/v1/Api/ListVolumesTypes",
    "k8s/v1/Api/ListVersions",
    "k8s/v1/Api/ListClusterTypes",
    "lb/v1/ZonedApi/ListLbTypes",
    "rdb/v1/Api/ListNodeTypes",
    "apple_silicon/v1alpha1/Api/ListOS",
    "apple_silicon/v1alpha1/Api/ListServerTypes",
    "serverless_sqldb/v1alpha1/Api/ListVersions",
    "datalab/v1beta1/Api/ListClusterVersions",
    "datalab/v1beta1/Api/ListNodeTypes",
    "datalab/v1beta1/Api/ListNotebookVersions",
    "transactional_email/v1alpha1/Api/ListOffers",
    "block/v1alpha1/Api/ListVolumeTypes",
    "instance/v2alpha1/Api/ListServerTypes",
];
const FAILED: &str = "catalog check failed; no retry";

struct Read {
    id: &'static str,
    run: fn(&str, Option<&Key>) -> Check<Observation>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Observation {
    Prepared,
    Matched,
    Rejected(&'static str),
    Stop(&'static str),
}

macro_rules! entry {
    ($($part:ident)::+, $place:expr, $request:expr $(,)?) => {{
        use cloud_sdk_scaleway::control::$($part)::+ as Op;
        Read {
            id: Op::ID,
            run: |target, key| {
                let build = || -> Result<_, ContractError> { Ok($request) };
                let request = build().map_err(|_| POLICY)?;
                inspect::<Op>(&request, $place, target, key)
            },
        }
    }};
}

mod routes;
use routes::READS;

fn approved<O: Operation>(request: &Prepared<'_, O>, target: &str) -> Check {
    if request
        .inspect(|method, path, body| method == Method::Get && path == target && body.is_none())
        .map_err(|_| POLICY)?
    {
        Ok(())
    } else {
        Err(POLICY)
    }
}

fn inspect<O: Operation>(
    request: &Record<'_, O>,
    place: Locality,
    target: &str,
    key: Option<&Key>,
) -> Check<Observation> {
    let info = OperationInfo::of::<O>();
    if info.experimental()
        || info.deprecated()
        || info.method() != Method::Get
        || info.risk() != Risk::Read
        || info.precondition()
        || info.sensitive_read()
    {
        return Err(POLICY);
    }
    let route = O::route(place).map_err(|_| POLICY)?;
    let account = AccountScope::Unscoped;
    let destination = Destination::control(route, account).map_err(|_| POLICY)?;
    let origin = EndpointIdentity::new(EndpointScheme::Https, "api.scaleway.com", 443, "/")
        .map_err(|_| POLICY)?;
    if destination.identity() != origin {
        return Err(POLICY);
    }

    let Some(key) = key else {
        let mock = MockTransport::new(&[]).with_endpoint(origin);
        let client =
            ControlClient::with_trusted_transport(route, account, mock).map_err(|_| POLICY)?;
        let prepared = client
            .prepare(request, Intent::default())
            .map_err(|_| POLICY)?;
        approved(&prepared, target)?;
        let mut storage = PlanStorage::new();
        let _ = prepared
            .review(Decision::Read, &mut storage)
            .map_err(|_| POLICY)?;
        return Ok(Observation::Prepared);
    };

    let timeouts = RequestTimeouts::new(Duration::from_secs(10), Duration::from_secs(3))
        .map_err(|_| POLICY)?;
    let client =
        ControlClient::blocking(route, account, key.for_client()?, timeouts).map_err(|_| FAILED)?;
    if client.destination() != destination {
        return Err(POLICY);
    }
    let prepared = client
        .prepare(request, Intent::default())
        .map_err(|_| POLICY)?;
    approved(&prepared, target)?;
    let mut storage = PlanStorage::new();
    let mut reviewed = prepared
        .review(Decision::Read, &mut storage)
        .map_err(|_| POLICY)?;
    let mut bytes = vec![0; 524_288];
    let mut retained = [0; 8192];
    let mut body = SecretBuffer::new(&mut bytes);
    let mut headers = SecretBuffer::new(&mut retained);
    let wall = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| FAILED)?;
    let start = Instant::now();
    let clock = || PermitTimestamp::from_seconds(start.elapsed().as_secs());
    let mut attempt = reviewed.authorize(clock()).map_err(|_| POLICY)?;
    let result = attempt.execute_blocking(
        &client,
        &clock,
        WallClockTimestamp::new(wall.as_secs()),
        body.as_mut_slice(),
        headers.as_mut_slice(),
    );
    match result {
        Ok(response)
            if response.metadata().status == StatusCode::OK
                && response.metadata().retry_after.is_none()
                && response.data().is_ok() =>
        {
            let counts = response.page().map(|p| (p.count(), p.total()));
            if complete_if_unpaged(O::ID, counts) {
                Ok(Observation::Matched)
            } else {
                Ok(Observation::Rejected("limit"))
            }
        }
        Err(CallError::Decode(ContractError::Allocation)) => Err(FAILED),
        Err(CallError::Decode(reason)) => Ok(Observation::Rejected(static_error(reason))),
        Err(CallError::Execute(error)) => Ok(Observation::Stop(
            match error.status().map(StatusCode::get) {
                Some(401 | 403) => "access-denied",
                Some(429) => "throttled",
                Some(300..=399) => "redirect",
                Some(500..=599) => "unavailable",
                Some(400..=499) => "not-accepted",
                _ => "no-checked-response",
            },
        )),
        _ => Err(FAILED),
    }
}

fn complete_if_unpaged(id: &str, counts: Option<(usize, Option<u64>)>) -> bool {
    if matches!(
        id,
        "lb/v1/ZonedApi/ListLbTypes" | "apple_silicon/v1alpha1/Api/ListOS"
    ) {
        return counts.is_some_and(|(len, total)| len <= 100 && u64::try_from(len).ok() == total);
    }
    true
}

#[test]
fn default_size_catalogs_require_bounded_complete_evidence() {
    for id in [
        "lb/v1/ZonedApi/ListLbTypes",
        "apple_silicon/v1alpha1/Api/ListOS",
    ] {
        assert!(complete_if_unpaged(id, Some((4, Some(4)))));
        assert!(complete_if_unpaged(id, Some((100, Some(100)))));
        for invalid in [
            None,
            Some((2, None)),
            Some((3, Some(4))),
            Some((101, Some(101))),
        ] {
            assert!(!complete_if_unpaged(id, invalid));
        }
    }
}

// Report only a coarse SDK category, never provider text, headers or payloads.
fn static_error(error: ContractError) -> &'static str {
    match error {
        ContractError::Value => "invalid-value",
        ContractError::Scope => "scope",
        ContractError::Duplicate => "duplicate",
        ContractError::Missing => "missing",
        ContractError::Limit => "limit",
        ContractError::Combination => "combination",
        _ => "decode",
    }
}

fn phase(reads: &[Read], pins: &str, mut visit: impl FnMut(&Read, &str) -> Check) -> Check {
    if reads.len() != CAP || reads.len() != pins.lines().count() {
        return Err(POLICY);
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut paths = std::collections::BTreeSet::new();
    for (read, row) in reads.iter().zip(pins.lines()) {
        let mut fields = row.split('\t');
        let id = fields.next().ok_or(POLICY)?;
        let digest = fields.next().ok_or(POLICY)?;
        let target = fields.next().ok_or(POLICY)?;
        if id != read.id
            || fields.next().is_some()
            || !ids.insert(id)
            || digest.len() != 64
            || !digest.bytes().all(|b| b.is_ascii_hexdigit())
            || !paths.insert(target.split('?').next().ok_or(POLICY)?)
        {
            return Err(POLICY);
        }
        visit(read, target)?;
    }
    Ok(())
}

fn preflight(read: &Read, target: &str) -> Check {
    match (read.run)(target, None) {
        Ok(Observation::Prepared) => Ok(()),
        _ => Err(POLICY),
    }
}

#[test]
#[ignore = "operator only: separate approval for the exact public catalog table"]
fn read_public_catalogs() -> Check {
    live(gate::Profile::Catalogs)
}

#[test]
#[ignore = "operator only: disjoint second table, with separate approval"]
fn read_extended_catalogs() -> Check {
    live(gate::Profile::ExtendedCatalogs)
}

#[test]
#[ignore = "operator only: separately approved schema recheck"]
fn recheck_public_schemas() -> Check {
    live(gate::Profile::RecheckCatalogs)
}

fn check_selection(reads: &[Read], selected: &[&str]) -> Check {
    let mut matched = reads
        .iter()
        .map(|read| read.id)
        .filter(|id| selected.contains(id));
    if matched.by_ref().eq(selected.iter().copied()) && !selected.is_empty() {
        Ok(())
    } else {
        Err(POLICY)
    }
}

fn live(profile: gate::Profile) -> Check {
    let terminal = std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
        && std::io::stderr().is_terminal();
    gate::admit(
        profile,
        terminal,
        std::env::args_os().skip(1),
        std::env::vars_os(),
        |home| {
            std::panic::set_hook(Box::new(|_| {}));
            gate::bounded(
                Duration::from_secs(180),
                || std::process::exit(124),
                || {
                    phase(READS, PINS, preflight)?;
                    check_selection(READS, &RECHECK)?;
                    let key = source::load(home)?;
                    walk(
                        profile,
                        |read, target| (read.run)(target, Some(&key)),
                        || std::thread::sleep(Duration::from_secs(1)),
                        |id, label| {
                            writeln!(std::io::stdout(), "catalog {id} {label}").map_err(|_| FAILED)
                        },
                    )
                },
            )
        },
    )
}

fn walk(
    profile: gate::Profile,
    mut send: impl FnMut(&Read, &str) -> Check<Observation>,
    mut delay: impl FnMut(),
    mut report: impl FnMut(&'static str, &'static str) -> Check,
) -> Check {
    let mut first = true;
    let mut index = 0usize;
    let mut rejected = false;
    phase(READS, PINS, |read, target| {
        let included = match profile {
            gate::Profile::Catalogs => index < PRIMARY,
            gate::Profile::ExtendedCatalogs => index >= PRIMARY,
            gate::Profile::RecheckCatalogs => RECHECK.contains(&read.id),
            gate::Profile::EdgeNodes => return Err(POLICY),
        };
        index = index.checked_add(1).ok_or(POLICY)?;
        if !included {
            return Ok(());
        }
        if !first {
            delay();
        }
        first = false;
        let (label, result) = match send(read, target) {
            Ok(Observation::Matched) => ("matched", Ok(())),
            Ok(Observation::Rejected(label)) => {
                rejected = true;
                (label, Ok(()))
            }
            Ok(Observation::Stop(label)) => (label, Err(FAILED)),
            _ => ("stopped", Err(FAILED)),
        };
        report(read.id, label)?;
        result
    })?;
    if rejected || first {
        Err(FAILED)
    } else {
        Ok(())
    }
}

#[test]
fn primary_and_extended_are_disjoint_and_complete() -> Check {
    let mut seen = std::collections::BTreeSet::new();
    for (profile, size) in [
        (gate::Profile::Catalogs, 15),
        (gate::Profile::ExtendedCatalogs, 16),
    ] {
        let mut ids = Vec::new();
        walk(
            profile,
            |read, _| {
                assert!(seen.insert(read.id));
                ids.push(read.id);
                Ok(Observation::Matched)
            },
            || {},
            |_, _| Ok(()),
        )?;
        assert_eq!(ids.len(), size);
        if size == 16 {
            assert_eq!(ids.first(), Some(&"apple_silicon/v1alpha1/Api/ListOS"));
            assert_eq!(
                ids.last(),
                Some(&"instance/v2alpha1/VolumeApi/ListVolumeTypes")
            );
        }
    }
    assert_eq!(seen.len(), CAP);
    Ok(())
}

#[test]
fn recheck_only_visits_previous_typed_rejections() -> Check {
    check_selection(READS, &RECHECK)?;
    let mut invalid = RECHECK;
    invalid.swap(0, 1);
    assert!(check_selection(READS, &invalid).is_err());
    assert!(check_selection(READS, &[]).is_err());
    assert!(check_selection(READS, &["unknown"]).is_err());
    assert!(check_selection(READS, &[RECHECK[0], RECHECK[0]]).is_err());
    let mut seen = Vec::new();
    walk(
        gate::Profile::RecheckCatalogs,
        |read, _| {
            seen.push(read.id);
            Ok(Observation::Matched)
        },
        || {},
        |_, _| Ok(()),
    )?;
    let expected: Vec<_> = READS
        .iter()
        .enumerate()
        .filter(|(index, _)| matches!(index, 2 | 3 | 5..=7 | 9 | 15..=20 | 27..=29))
        .map(|(_, read)| read.id)
        .collect();
    assert_eq!(seen, expected);
    assert_eq!(seen, RECHECK);
    Ok(())
}

#[test]
fn finite_walk_stops_without_retrying_or_following_pages() {
    for (outcome, success, attempts) in [
        (Ok(Observation::Matched), true, PRIMARY),
        (Ok(Observation::Rejected("missing")), false, PRIMARY),
        (Ok(Observation::Stop("throttled")), false, 2),
        (Ok(Observation::Stop("access-denied")), false, 2),
        (Err(FAILED), false, 2),
        (Ok(Observation::Prepared), false, 2),
    ] {
        let mut seen = std::collections::BTreeSet::new();
        let mut reports = Vec::new();
        let mut delays = Vec::new();
        let result = walk(
            gate::Profile::Catalogs,
            |read, _| {
                assert!(seen.insert(read.id));
                if seen.len() == 2 {
                    outcome
                } else {
                    Ok(Observation::Matched)
                }
            },
            || delays.push(()),
            |id, label| {
                reports.push((id, label));
                Ok(())
            },
        );
        assert_eq!(seen.len(), attempts);
        assert_eq!(reports.len(), attempts);
        assert_eq!(delays.len(), attempts.saturating_sub(1));
        assert_eq!(result.is_ok(), success);
    }
}

#[test]
fn invalid_catalog_inventories_do_not_authorize_requests() -> Check {
    let first = PINS.lines().next().ok_or(POLICY)?;
    let second = PINS.lines().nth(1).ok_or(POLICY)?;
    for bad in [
        PINS.replacen(first, "", 1),
        PINS.replacen(second, first, 1),
        PINS.replacen("fr-par-1", "nl-ams-1", 1),
        PINS.replacen("page_size=3", "page_size=4", 1),
        format!("{PINS}{first}"),
    ] {
        assert!(phase(READS, &bad, preflight).is_err());
    }
    Ok(())
}

#[test]
fn public_catalog_requests_are_exact_unscoped_reads() -> Check {
    let mut refused = Vec::new();
    phase(READS, PINS, |read, target| {
        if preflight(read, target).is_err() {
            refused.push(read.id);
        }
        assert!(preflight(read, "/").is_err());
        Ok(())
    })?;
    assert_eq!(refused, Vec::<&str>::new());
    Ok(())
}
