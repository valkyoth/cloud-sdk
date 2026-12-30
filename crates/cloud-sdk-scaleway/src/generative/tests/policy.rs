use super::*;
use crate::{credentials::CredentialError, workflow::WorkflowError};

#[test]
fn explicit_project_scope_cannot_be_substituted_or_charged_without_confirmation() {
    let mode = GenerativePath::Project;
    let dst = ok(Destination::generative(project(), mode));
    let input = chat();
    let mut work = Workspace::default();
    let mut storage = [0; 512];
    assert_eq!(
        Request::ListModels
            .prepare(project(), mode, LIMITS, &mut work, &mut storage)
            .err(),
        Some(Error::Binding)
    );
    let p = ok(Request::Chat(&input).prepare(project(), mode, LIMITS, &mut work, &mut storage));
    let path = alloc::format!("/{PROJECT}/v1/chat/completions");
    let client = Wire::new(Method::Post, &path, CHAT_REPLY);
    let mut scratch = [0; 4096];
    let mut digest = [0; 32];
    assert_eq!(
        p.confirm(
            confirm(dst, Approval::Mutation),
            &mut scratch,
            &mut digest,
            &FixtureDigest
        )
        .err(),
        Some(Error::Workflow(WorkflowError::WrongApproval))
    );
    let other = ok(ProjectId::new("22222222-2222-4222-8222-222222222222"));
    let other_dst = ok(Destination::generative(other, mode));
    assert_eq!(
        p.confirm(
            confirm(other_dst, cost()),
            &mut scratch,
            &mut digest,
            &FixtureDigest
        )
        .err(),
        Some(Error::Workflow(WorkflowError::ScopeMismatch))
    );
    assert_eq!(
        p.confirm(confirm(dst, cost()), &mut [], &mut digest, &FixtureDigest)
            .err(),
        Some(Error::Fingerprint)
    );
    for assigned in [destination(), other_dst, dst] {
        let mut bytes = [0; 512];
        let owner = owner(assigned, &mut bytes);
        let held = snapshot(&owner, assigned);
        let mut plan = ok(p.confirm(
            confirm(dst, cost()),
            &mut scratch,
            &mut digest,
            &FixtureDigest,
        ));
        let mut permit = ok(plan.authorize(at()));
        let result = execute(ok(permit.begin(at())), &client, &held, &mut gate(), 1);
        if assigned == dst {
            ok(result);
        } else {
            let error = result.err().unwrap_or_else(|| unreachable!());
            assert!(matches!(
                error.error(),
                Error::Credential(CredentialError::Scope(_))
            ));
            assert_eq!(permit.delivery(), Delivery::Failed(DeliveryPhase::NotSent));
            assert_eq!(client.count(), 0);
        }
    }
    assert_eq!(client.count(), 1);
}

#[test]
fn redirected_rejected_and_throttled_responses_never_replay() {
    for status in [307, 401, 403, 429, 503] {
        let mut bytes = [0; 512];
        let owner = owner(destination(), &mut bytes);
        let held = snapshot(&owner, destination());
        let mut client = Wire::new(
            Method::Post,
            "/v1/chat/completions",
            br#"{"error":{"message":"private-error"}}"#,
        );
        client.status = StatusCode::new(status).unwrap_or_else(|| unreachable!());
        client.headers = &[("retry-after", b"2")];
        let mut limiter = gate();
        let mut work = Workspace::default();
        let mut storage = [0; 2048];
        let input = chat();
        let p = ok(Request::Chat(&input).prepare(
            project(),
            GenerativePath::DefaultProject,
            LIMITS,
            &mut work,
            &mut storage,
        ));
        let mut digest = [0; 32];
        let mut plan = ok(p.confirm(
            confirm(destination(), cost()),
            &mut [0; 4096],
            &mut digest,
            &FixtureDigest,
        ));
        let mut permit = ok(plan.authorize(at()));
        let failure = execute(ok(permit.begin(at())), &client, &held, &mut limiter, 2)
            .err()
            .unwrap_or_else(|| unreachable!());
        assert_eq!(failure.observed_status(), Some(client.status));
        assert_eq!(
            permit.delivery(),
            Delivery::Failed(DeliveryPhase::ResponseStarted)
        );
        assert!(permit.begin(at()).is_err());
        assert_eq!(
            owner.status().1,
            if status == 401 || status == 403 {
                CredentialAttemptStatus::Rejected
            } else {
                CredentialAttemptStatus::Open
            }
        );
        assert_eq!(client.count(), 1);
        if status >= 400 {
            assert!(matches!(
                ok(limiter.check(p.rate_scope(), Time.monotonic())),
                GateDecision::Wait { .. }
            ));
        }
        assert!(!alloc::format!("{failure:?}").contains("private-"));
    }
}

#[test]
fn empty_model_reply_retains_the_observed_success_status() {
    let mut assignment = [0; 512];
    let owner = owner(destination(), &mut assignment);
    let held = snapshot(&owner, destination());
    let mut work = Workspace::default();
    let prepared = ok(Request::ListModels.prepare(
        project(),
        GenerativePath::DefaultProject,
        LIMITS,
        &mut work,
        &mut [],
    ));
    let client = Wire::new(Method::Get, "/v1/models", &[]);
    let mut rate = gate();
    for mode in 0..3 {
        let Err(failure) = execute(ok(prepared.read()), &client, &held, &mut rate, mode) else {
            unreachable!("model listing requires a body")
        };
        assert_eq!(failure.phase(), DeliveryPhase::ResponseStarted);
        assert_eq!(failure.observed_status(), Some(StatusCode::OK));
        assert_eq!(*failure.error(), Error::Response);
        assert_eq!(owner.status().1, CredentialAttemptStatus::Open);
    }
    assert_eq!(client.count(), 3);
}

#[test]
fn quota_success_malformed_metadata_and_origin_fail_closed() {
    let mut assignment = [0; 512];
    let held = snapshot(&owner(destination(), &mut assignment), destination());
    let mut client = Wire::new(Method::Get, "/v1/models", MODEL_LIST);
    let mut work = Workspace::default();
    let p = ok(Request::ListModels.prepare(
        project(),
        GenerativePath::DefaultProject,
        LIMITS,
        &mut work,
        &mut [],
    ));
    let mut limiter = gate();
    client.origin = ok(EndpointIdentity::new(
        EndpointScheme::Https,
        "other.example",
        443,
        "/",
    ));
    let fail = execute(ok(p.read()), &client, &held, &mut limiter, 0)
        .err()
        .unwrap_or_else(|| unreachable!());
    assert_eq!(*fail.error(), Error::Binding);
    assert_eq!(client.count(), 0);
    client.origin = destination().identity();
    client.headers = &[
        ("x-ratelimit-limit-tokens", b"40"),
        ("x-ratelimit-remaining-tokens", b"0"),
        ("x-ratelimit-reset-tokens", b"1.2s"),
    ];
    ok(execute(ok(p.read()), &client, &held, &mut limiter, 0));
    let fail = execute(ok(p.read()), &client, &held, &mut limiter, 0)
        .err()
        .unwrap_or_else(|| unreachable!());
    assert_eq!(*fail.error(), Error::CoolingDown);
    assert_eq!(client.count(), 1);
    client.headers = &[("x-ratelimit-limit-tokens", b"1")];
    let mut limiter = gate();
    assert!(matches!(
        execute(ok(p.read()), &client, &held, &mut limiter, 0),
        Ok(Reply::Models(_))
    ));
    let error = crate::progress::ProgressError::InvalidHeader;
    assert_eq!(limiter.check(p.rate_scope(), Time.monotonic()), Err(error));
    let Err(fail) = execute(ok(p.read()), &client, &held, &mut limiter, 0) else {
        unreachable!()
    };
    assert_eq!(fail.phase(), DeliveryPhase::NotSent);
    assert_eq!(*fail.error(), Error::Progress(error));
    assert_eq!(client.count(), 2);
}

#[test]
fn cancelled_billable_attempt_never_rearms_and_clears_every_buffer() {
    cancelled(Request::Chat(&chat()), "/v1/chat/completions", CHAT_REPLY);
}

pub(super) fn cancelled(request: Request<'_>, path: &str, reply: &[u8]) {
    let mut work = Workspace::default();
    let mut storage = [0; 1024];
    let prepared = ok(request.prepare(
        project(),
        GenerativePath::DefaultProject,
        LIMITS,
        &mut work,
        &mut storage,
    ));
    for poll in [false, true] {
        let mut digest = [0; 32];
        let mut plan = ok(prepared.confirm(
            confirm(destination(), cost()),
            &mut [0; 4096],
            &mut digest,
            &FixtureDigest,
        ));
        let mut permit = ok(plan.authorize(at()));
        let mut assignment = [0; 512];
        let owner = owner(destination(), &mut assignment);
        let held = snapshot(&owner, destination());
        let mut client = Wire::new(Method::Post, path, reply);
        client.pending = true;
        let mut limiter = gate();
        let mut body = [0xa5; 4096];
        let mut fields = [0xa5; 1024];
        {
            let call = ok(permit.begin(at()));
            let mut f = core::pin::pin!(call.execute_async(
                &client,
                &held,
                &Time,
                &mut limiter,
                Buffers::new(&mut body, &mut fields)
            ));
            if poll {
                assert!(
                    f.as_mut()
                        .poll(&mut Context::from_waker(Waker::noop()))
                        .is_pending()
                );
            }
        }
        assert_eq!(
            permit.delivery(),
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        assert!(permit.begin(at()).is_err());
        assert_eq!(
            owner.status().1,
            if poll {
                CredentialAttemptStatus::Rejected
            } else {
                CredentialAttemptStatus::Open
            }
        );
        assert_eq!(client.count(), usize::from(poll));
        assert!(body.iter().chain(&fields).all(|b| *b == 0));
    }
}
