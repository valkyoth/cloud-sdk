use super::*;
use crate::{endpoint::CockpitKind, identity::ResourceId};

#[test]
fn registry_basic_and_bearer_are_distinct_on_all_three_execution_paths() {
    for (method, body) in [
        (Method::Get, b"".as_slice()),
        (Method::Patch, b""),
        (Method::Put, b"data"),
    ] {
        let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
        let fields = headers();
        let plan = Plan::new(registry(), &mut audience, PATH, method, &fields, body);
        let password = plan.snapshot(product());
        exercise(&plan, &Probe::new(&plan, BASIC), || {
            TransferAuth::registry_basic(&password)
        });
        let token = plan.snapshot(bearer());
        exercise(&plan, &Probe::new(&plan, BEARER), || {
            TransferAuth::registry_bearer(&token)
        });
    }
}

#[test]
fn cockpit_never_falls_back_to_a_different_token_encoding() {
    let mut host = [0; 253];
    let destination = ok(Destination::cockpit(
        project(),
        Region::FrPar,
        CockpitKind::Metrics,
        ok(ResourceId::new(OTHER)),
        &mut host,
    ));
    for (method, path) in [(Method::Get, "/federate"), (Method::Post, "/api/v1/push")] {
        let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
        let fields = headers();
        let plan = Plan::new(destination, &mut audience, path, method, &fields, &[]);
        let token = plan.snapshot(product());
        for (scheme, expected) in [
            (CockpitAuth::Token, "fixture"),
            (CockpitAuth::Basic, BASIC),
            (CockpitAuth::Bearer, BEARER),
        ] {
            exercise(&plan, &Probe::new(&plan, expected), || {
                TransferAuth::cockpit(&token, scheme)
            });
        }
    }
}

#[test]
fn generative_tokens_have_their_own_audience_and_project_mode() {
    let destination = ok(Destination::generative(
        project(),
        GenerativePath::DefaultProject,
    ));
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let plan = Plan::new(
        destination,
        &mut audience,
        "/v1/models",
        Method::Get,
        &[],
        &[],
    );
    let token = plan.snapshot(bearer());
    exercise(&plan, &Probe::new(&plan, BEARER), || {
        TransferAuth::generative(&token)
    });
}

#[test]
fn transport_limits_are_applied_after_choosing_the_exact_encoding() {
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let plan = Plan::get(&mut audience);
    for (basic, len) in [(true, 755), (true, 1024), (false, 1018)] {
        let mut bytes = alloc::vec![b'a'; len];
        let password = plan.snapshot(ok(ProductToken::from_mut_bytes(&mut bytes)));
        assert!(bytes.iter().all(|b| *b == 0));
        bytes.fill(b'a');
        let bearer = plan.snapshot(ok(BearerToken::from_mut_bytes(&mut bytes)));
        let auth = if basic {
            TransferAuth::registry_basic(&password)
        } else {
            TransferAuth::registry_bearer(&bearer)
        };
        let call = plan.call(auth);
        let mut scratch = [0xa5; 8];
        let mut output = [0xa5; 4];
        let mut sink = ok(StreamFixtureSink::new(&mut output, 1));
        let client = Probe::new(&plan, BEARER);
        let failure = ready(call.download_local(
            &client,
            NOW,
            &mut sink,
            &mut scratch,
            &mut StreamOutcome::new(),
        ))
        .err()
        .unwrap_or_else(|| unreachable!());
        assert_eq!(failure.phase(), DeliveryPhase::NotSent);
        assert!(matches!(
            failure.into_error(),
            TransferFailure::Admission(DataError::Encoding)
        ));
        assert_eq!(client.calls(), 0);
        assert_eq!(sink.aborted_with(), Some(StreamPartialState::Clean));
        ok(password.reserve_dispatch(plan.scope, NOW)).complete();
        ok(bearer.reserve_dispatch(plan.scope, NOW)).complete();
    }
}

#[test]
fn caller_supplied_credential_paths_and_override_aliases_are_never_combined() {
    for name in [
        "X-Auth-Token",
        "X-Token",
        "x_scope_orgid",
        "X-Scope-OrgID",
        "X-Api-Key",
        "Forwarded",
        "X-Forwarded-Host",
        "Cookie",
        "X-HTTP-Method-Override",
        "Accept-Encoding",
        "Content-Encoding",
        "Expect",
    ] {
        let fields = [ok(RequestHeader::sensitive(name, "fixture"))];
        let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
        let plan = Plan::new(registry(), &mut audience, PATH, Method::Get, &fields, &[]);
        let token = plan.snapshot(bearer());
        assert_eq!(
            DataTransfer::new(
                plan.bound,
                plan.operation(true),
                plan.stream,
                TransferAuth::registry_bearer(&token)
            )
            .err(),
            Some(DataError::Field)
        );
    }
    for key in ["token", "access_token", "X-Amz-Signature", "X-Auth-Token"] {
        let path = alloc::format!("{PATH}?{key}=fixture");
        let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
        let plan = Plan::new(registry(), &mut audience, &path, Method::Get, &[], &[]);
        let token = plan.snapshot(bearer());
        assert_eq!(
            DataTransfer::new(
                plan.bound,
                plan.operation(true),
                plan.stream,
                TransferAuth::registry_bearer(&token)
            )
            .err(),
            Some(DataError::Field)
        );
    }
}
