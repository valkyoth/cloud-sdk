use super::*;
use crate::endpoint::EndpointError;
use cloud_sdk::authentication::{CredentialAttemptError, CredentialLifetime, ScopeValue};

fn refused<'a>(
    plan: &Plan<'a>,
    snapshot: &'a CredentialSnapshot<'a, BearerToken>,
    client: &Probe<'_>,
    at: CredentialTimestamp,
) -> DataError {
    let mut scratch = [0xa5; 32];
    let mut bytes = [0xa5; 32];
    let mut sink = ok(StreamFixtureSink::new(&mut bytes, 2));
    let mut outcome = StreamOutcome::new();
    let call = plan.call(TransferAuth::registry_bearer(snapshot));
    let failure = call
        .download_blocking(client, at, &mut sink, &mut scratch, &mut outcome)
        .err()
        .unwrap_or_else(|| unreachable!());
    assert_eq!(failure.phase(), DeliveryPhase::NotSent);
    assert_eq!(client.calls(), 0);
    assert_eq!(scratch, [0; 32]);
    assert_eq!(sink.aborted_with(), Some(StreamPartialState::Clean));
    assert_eq!(outcome.state(), StreamState::NotStarted);
    let TransferFailure::Admission(error) = failure.into_error() else {
        unreachable!()
    };
    error
}

#[test]
fn endpoint_checks_run_before_and_after_admission() {
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let plan = Plan::get(&mut audience);
    let owner = plan.owner(bearer());
    let snapshot = ok(owner.snapshot(plan.scope, NOW));
    let original = registry().identity();
    for (scheme, host, port, path) in [
        (EndpointScheme::Http, original.host(), 443, "/"),
        (EndpointScheme::Https, "other.example", 443, "/"),
        (EndpointScheme::Https, original.host(), 8443, "/"),
        (EndpointScheme::Https, original.host(), 443, "/v2"),
    ] {
        let substituted = ok(EndpointIdentity::new(scheme, host, port, path));
        for late in [false, true] {
            let mut probe = Probe::new(&plan, BEARER);
            if late {
                probe.changed = Some(substituted)
            } else {
                probe.endpoint = substituted
            }
            assert_eq!(
                refused(&plan, &snapshot, &probe, NOW),
                DataError::Endpoint(EndpointError::DestinationMismatch)
            );
            ok(snapshot.reserve_dispatch(plan.scope, NOW)).complete();
        }
    }
}

#[test]
fn direction_and_aggregate_header_failures_abort_without_spending_the_generation() {
    let names = (0..MAX_REQUEST_HEADERS)
        .map(|index| alloc::format!("X-Fixture-{index}"))
        .collect::<alloc::vec::Vec<_>>();
    let fields = names
        .iter()
        .map(|name| ok(RequestHeader::new(name, "value")))
        .collect::<alloc::vec::Vec<_>>();
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let plan = Plan::new(registry(), &mut audience, PATH, Method::Get, &fields, &[]);
    let snapshot = plan.snapshot(bearer());
    assert_eq!(
        refused(&plan, &snapshot, &Probe::new(&plan, BEARER), NOW),
        DataError::Transport(TransferError::InvalidHeaders)
    );
    ok(snapshot.reserve_dispatch(plan.scope, NOW)).complete();

    let mut second = [0; MAX_SCOPE_VALUE_BYTES];
    let fields = headers();
    let upload = Plan::new(registry(), &mut second, PATH, Method::Put, &fields, b"data");
    assert_eq!(
        refused(&upload, &snapshot, &Probe::new(&upload, BEARER), NOW),
        DataError::Stream
    );
    ok(snapshot.reserve_dispatch(plan.scope, NOW)).complete();
}

#[test]
fn custom_registry_needs_its_own_exact_assignment_even_with_an_identical_namespace() {
    let authority = ok(EndpointIdentity::new(
        EndpointScheme::Https,
        "registry.example",
        8443,
        "/",
    ));
    let custom = AcknowledgedCustomEndpoint::new(
        authority,
        CustomEndpointAcknowledgement::trusted_operator_configuration(),
    );
    let mut official_audience = [0; MAX_SCOPE_VALUE_BYTES];
    let official = Plan::get(&mut official_audience);
    let mut custom_audience = [0; MAX_SCOPE_VALUE_BYTES];
    let custom = Plan::new(
        ok(registry().with_custom_origin(custom)),
        &mut custom_audience,
        PATH,
        Method::Get,
        &[],
        &[],
    );
    let official_token = official.snapshot(bearer());
    let custom_token = custom.snapshot(bearer());
    for (destination, wrong) in [(&custom, &official_token), (&official, &custom_token)] {
        assert!(matches!(
            refused(destination, wrong, &Probe::new(destination, BEARER), NOW),
            DataError::Credential(CredentialError::Scope(_))
        ));
    }
    exercise(&custom, &Probe::new(&custom, BEARER), || {
        TransferAuth::registry_bearer(&custom_token)
    });
}

#[test]
fn exact_account_namespace_origin_and_service_cannot_be_substituted() {
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let plan = Plan::get(&mut audience);
    let mut other_audience = [0; MAX_SCOPE_VALUE_BYTES];
    let other = ok(Destination::registry(
        project(),
        Region::FrPar,
        ok(ResourceName::new("other")),
    ));
    assert_eq!(other.identity(), registry().identity());
    let namespace = ok(ok(other.authentication(&mut other_audience)).credential_scope());
    for scope in [
        plan.scope.with_organization(ok(ScopeValue::new(OTHER))),
        plan.scope.with_project(ok(ScopeValue::new(OTHER))),
        namespace,
        ok(CredentialScope::new(
            cloud_sdk::service_id!("other"),
            registry().identity(),
            ok(ScopeValue::new("fixture")),
        )),
        ok(CredentialScope::new(
            registry().service(),
            ok(EndpointIdentity::new(
                EndpointScheme::Https,
                "other.example",
                443,
                "/",
            )),
            ok(ScopeValue::new("fixture")),
        )),
    ] {
        let owner = ok(Credentials::new(scope, bearer(), None, NOW));
        let snapshot = ok(owner.snapshot(scope, NOW));
        assert!(matches!(
            refused(&plan, &snapshot, &Probe::new(&plan, BEARER), NOW),
            DataError::Credential(CredentialError::Scope(_))
        ));
        ok(snapshot.reserve_dispatch(scope, NOW)).complete();
    }
}

#[test]
fn stale_busy_rejected_and_expired_snapshots_never_dispatch() {
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let plan = Plan::get(&mut audience);
    let probe = Probe::new(&plan, BEARER);
    let mut owner = plan.owner(bearer());
    let first = ok(owner.snapshot(plan.scope, NOW));
    let rejection = |error| DataError::Credential(CredentialError::Attempt(error));
    let dispatch = ok(first.reserve_dispatch(plan.scope, NOW));
    assert_eq!(
        refused(&plan, &first, &probe, NOW),
        rejection(CredentialAttemptError::DispatchBusy)
    );
    dispatch.complete();
    ok(owner.rotate(bearer(), None, NOW));
    assert_eq!(
        refused(&plan, &first, &probe, NOW),
        rejection(CredentialAttemptError::StaleGeneration)
    );
    let current = ok(owner.snapshot(plan.scope, NOW));
    ok(owner.revoke());
    assert_eq!(
        refused(&plan, &current, &probe, NOW),
        rejection(CredentialAttemptError::GenerationRejected)
    );

    let lifetime = ok(CredentialLifetime::from_expires_in(NOW, 20, 1));
    let expiring = ok(Credentials::new(plan.scope, bearer(), Some(lifetime), NOW));
    let held = ok(expiring.snapshot(plan.scope, CredentialTimestamp::from_seconds(12)));
    assert_eq!(
        refused(&plan, &held, &probe, NOW),
        DataError::Credential(CredentialError::ClockRollback)
    );
    assert_eq!(
        refused(&plan, &held, &probe, lifetime.expires_at()),
        DataError::Credential(CredentialError::Expired)
    );
}
