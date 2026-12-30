use super::*;
use crate::{
    credentials::{CredentialError, Credentials, ProductToken},
    endpoint::CockpitKind,
    identity::{ProjectId, Region, ResourceId},
    workflow::{Approval, Resolution},
};
use alloc::{format, string::String, sync::Arc};
use cloud_sdk::{
    Method,
    authentication::{CredentialLifetime, CredentialTimestamp},
    operation::{CurrencyCode, PermitTimestamp, PermitValidity, PlanCost},
    transport::DeliveryPhase,
};
use core::{
    cell::Cell,
    future::{Future, pending},
    pin::pin,
    sync::atomic::{AtomicUsize, Ordering::SeqCst},
    task::{Context, Poll, Waker},
};

mod admission;
mod cancellation;
mod delivery;
mod messages;
mod mock;
use mock::*;

const PROJECT: &str = "11111111-2222-4333-8444-555555555555";
const SOURCE: &str = "22222222-2222-4333-8444-555555555555";
const OTHER: &str = "33333333-2222-4333-8444-555555555555";
const HOST: &str = "22222222-2222-4333-8444-555555555555.logs.cockpit.fr-par.scw.cloud";
const QUERY: Query<'_> = Query {
    query: r#"{app="api"} |= "a +&=/?%""#,
    delay_for: 2,
    limit: 5,
    start: 1_699_999_990_123_456_789,
};
const LIMITS: Limits = Limits {
    message_bytes: 2048,
    wire_bytes: 8192,
    frames: 9,
    entries: 6,
    lookback_seconds: 20,
};
const TARGET: &str = concat!(
    "/loki/api/v1/tail?query=%7Bapp%3D%22api%22%7D%20%7C%3D%20%22a%20%2B%26%3D%2F%3F%25%22",
    "&delay_for=2&limit=5&start=1699999990123456789"
);
const MESSAGE: &str = r#"{"streams":[{"stream":{"app":"api"},"values":[["1700000000000000001","one\n"],["1699999990123456789","two"],["1699999990123456789","two"]]}],"dropped_entries":[{"timestamp":"1699999990999999999","labels":{"app":"api"}}]}"#;
const DROPS: &str =
    r#"{"dropped_entries":[{"timestamp":"1700000000000000000","labels":{"app":"worker"}}]}"#;
const SIMPLE: &str = r#"{"streams":[{"stream":{},"values":[["1700000000000000000","ok"]]}]}"#;

fn ok<T, E: core::fmt::Debug>(r: Result<T, E>) -> T {
    r.unwrap_or_else(|e| unreachable!("bad offline fixture: {e:?}"))
}
fn project() -> ProjectId<'static> {
    ok(ProjectId::new(PROJECT))
}
fn source() -> Source<'static> {
    ok(Source::new(
        project(),
        Region::FrPar,
        CockpitKind::Logs,
        ok(ResourceId::new(SOURCE)),
    ))
}
fn logs() -> LogSource<'static> {
    ok(LogSource::new(source(), project()))
}
fn endpoint() -> Endpoint<'static> {
    ok(Endpoint::verify(logs(), "wss", HOST, 443, "/"))
}

fn now() -> Observation {
    Observation {
        monotonic: CredentialTimestamp::from_seconds(10),
        utc: PermitTimestamp::from_seconds(1_700_000_000),
        cancelled: false,
    }
}
fn budget() -> Budget {
    let cost = ok(PlanCost::new(ok(CurrencyCode::new("EUR")), 6, 1, 2));
    Budget {
        approval: Approval::BillableRead(cost),
        validity: ok(PermitValidity::new(
            now().utc,
            PermitTimestamp::from_seconds(1_700_000_060),
        )),
        max_delay_seconds: 5,
        timeout_seconds: 30,
    }
}

fn token() -> ProductToken {
    let mut synthetic = *b"synthetic-token";
    let token = ok(ProductToken::from_mut_bytes(&mut synthetic));
    assert!(synthetic.iter().all(|v| *v == 0));
    token
}
fn lifetime(seconds: u32) -> Option<CredentialLifetime> {
    Some(ok(CredentialLifetime::from_expires_in(
        now().monotonic,
        seconds,
        1,
    )))
}
fn owner<'a>(host: &'a mut [u8], audience: &'a mut [u8]) -> Credentials<'a, ProductToken> {
    let dest = ok(source().destination(host));
    let scope = ok(ok(dest.authentication(audience)).credential_scope());
    ok(Credentials::new(
        scope,
        token(),
        lifetime(60),
        now().monotonic,
    ))
}
fn session<'a>(owner: &Credentials<'a, ProductToken>) -> Session<'a> {
    // The connector independently expects submission 17 after resuming at 16.
    resume(owner, 16)
}
fn resume<'a>(owner: &Credentials<'a, ProductToken>, highest: u64) -> Session<'a> {
    ok(Session::new(
        logs(),
        Grant::ReadLogs,
        owner,
        now().monotonic,
        highest,
    ))
}
fn next_submission(session: &Session<'_>) -> u64 {
    session
        .high_water_mark()
        .checked_add(1)
        .unwrap_or_else(|| unreachable!("submission counter exhausted"))
}
fn prepare(storage: &mut [u8]) -> Prepared<'_> {
    ok(QUERY.prepare(logs(), LIMITS, storage))
}
fn permit<'p, 'a>(session: &'p mut Session<'a>, storage: &'p mut [u8]) -> Permit<'p, 'a> {
    ok(session.authorize(prepare(storage), next_submission(session), budget()))
}
fn report(session: &Session<'_>) -> Report {
    ok(session.last_submission().ok_or(Error::Intent))
}
fn ready<F: Future>(f: F) -> F::Output {
    match pin!(f).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => unreachable!("synthetic operation stalled"),
    }
}
fn send<F: Future + Send>(f: F) -> F::Output {
    ready(f)
}
fn visit(_: &Event) -> Flow {
    Flow::Continue
}
fn cleared(buf: &[u8]) {
    assert!(buf.iter().all(|v| *v == 0));
}

fn run(
    mode: u8,
    permit: Permit<'_, '_>,
    connector: &Mock<'_>,
    visit: impl FnMut(&Event) -> Flow + Send,
) -> Result<Report, Error> {
    let mut scratch = [7; 2050];
    let result = match mode {
        0 => permit.execute_blocking(connector, now, &mut scratch, visit),
        1 => send(permit.execute_async(connector, now, &mut scratch, visit)),
        _ => ready(permit.execute_local_async(connector, now, &mut scratch, visit)),
    };
    cleared(&scratch);
    result
}

#[test]
fn log_tail_exact_wss_three_modes() {
    for mode in 0..3 {
        let mut host = [0; 253];
        let mut audience = [0; 256];
        let owner = owner(&mut host, &mut audience);
        let mut session = session(&owner);
        let mut target = [5; 512];
        let mock = Mock::new(&[
            Step::Ping,
            Step::Text(MESSAGE),
            Step::Text(DROPS),
            Step::Close,
        ]);
        let req = prepare(&mut target);
        assert_eq!(req.limits(), LIMITS);
        assert_eq!(req.target(), TARGET);
        assert_eq!(req.source(), logs());
        let approved = ok(session.authorize(req, next_submission(&session), budget()));
        assert_eq!(
            approved.cost(),
            ok(PlanCost::new(ok(CurrencyCode::new("EUR")), 6, 1, 2))
        );
        let mut seen = 0u8;
        let result = ok(run(mode, approved, &mock, |event| {
            let [drop] = event.dropped_entries.as_slice() else {
                unreachable!()
            };
            let [(name, value)] = drop.labels.as_slice() else {
                unreachable!()
            };
            name.with_text(|v| assert_eq!(v, "app"));
            assert!(!format!("{event:?}").contains("worker"));
            match seen {
                0 => {
                    let [stream] = event.streams.as_slice() else {
                        unreachable!()
                    };
                    let [first, second, repeated] = stream.lines.as_slice() else {
                        unreachable!()
                    };
                    first.message.with_text(|v| assert_eq!(v, "one\n"));
                    assert_eq!(first.nanos, 1_700_000_000_000_000_001);
                    assert_eq!(second.nanos, QUERY.start);
                    assert_eq!(repeated.nanos, second.nanos);
                    assert_eq!(repeated.message, second.message);
                    assert_eq!(drop.nanos, 1_699_999_990_999_999_999);
                    value.with_text(|v| assert_eq!(v, "api"));
                    assert_eq!(stream.labels, drop.labels);
                    seen = 1;
                }
                1 => {
                    assert!(event.streams.is_empty());
                    assert_eq!(drop.nanos, 1_700_000_000_000_000_000);
                    value.with_text(|v| assert_eq!(v, "worker"));
                    seen = 2;
                }
                _ => unreachable!("extra event"),
            }
            Flow::Continue
        }));
        assert_eq!(seen, 2);
        mock.counts(1, 1, 4, 1);
        assert_eq!(result, report(&session));
        assert_eq!(result.outcome, Ok(Stop::Closed));
        assert_eq!(result.phase, DeliveryPhase::ResponseStarted);
        assert_eq!(result.status, Some(101));
        assert_eq!(
            result.progress,
            Progress {
                frames: 6,
                wire_bytes: MESSAGE.len().saturating_add(DROPS.len()).saturating_add(19),
                received: 2,
                checked: 2,
                accepted: 2,
                lines: 3,
                reported_drops: 2,
            }
        );
        assert!(!result.needs_reconciliation());
        cleared(&target);
    }
}
