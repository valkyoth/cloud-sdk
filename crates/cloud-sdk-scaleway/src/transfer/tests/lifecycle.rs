use super::*;
use CredentialAttemptStatus::{Open, Rejected};
use cloud_sdk::{authentication::CredentialAttemptError, operation::ResponsePolicyError};

struct HoldingCommit<'a>(StreamFixtureSink<'a>);

impl AsyncStreamSink for HoldingCommit<'_> {
    type Error = cloud_sdk_testkit::StreamFixtureError;
    async fn write_chunk<'a>(&'a mut self, input: &'a [u8]) -> Result<usize, Self::Error> {
        AsyncStreamSink::write_chunk(&mut self.0, input).await
    }

    async fn commit(&mut self) -> Result<(), Self::Error> {
        assert_eq!(self.0.bytes(), b"data");
        core::future::pending().await
    }

    fn abort(&mut self, partial: StreamPartialState) {
        assert!(self.0.aborted_with().is_none());
        AsyncStreamSink::abort(&mut self.0, partial);
    }
}

#[test]
fn download_cancelled_during_commit_rolls_back_once_and_closes_the_generation() {
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let plan = Plan::get(&mut audience);
    let client = Probe::new(&plan, BEARER);
    let owner = plan.owner(bearer());
    let snapshot = ok(owner.snapshot(plan.scope, NOW));
    let call = plan.call(TransferAuth::registry_bearer(&snapshot));
    let mut bytes = [0xa5; 8];
    let mut scratch = [0xa5; 8];
    let mut outcome = StreamOutcome::new();
    let mut sink = HoldingCommit(ok(StreamFixtureSink::new(&mut bytes, 2)));
    {
        let mut future = pin!(send(call.download_async(
            &client,
            NOW,
            &mut sink,
            &mut scratch,
            &mut outcome
        )));
        for _ in 0..2 {
            assert!(
                future
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            );
        }
        assert_eq!(
            owner.revoke(),
            Err(CredentialError::Attempt(
                CredentialAttemptError::DispatchBusy
            ))
        );
    }
    assert_eq!(sink.0.writes(), 2);
    assert_eq!(
        sink.0.aborted_with(),
        Some(StreamPartialState::RollbackRequired)
    );
    assert!(!sink.0.is_committed());
    assert_eq!(outcome.state(), StreamState::Cancelled);
    assert_eq!(bytes, [0; 8]);
    assert_eq!(scratch, [0; 8]);
    assert_eq!(owner.status().1, Rejected);
    assert_eq!(client.calls(), 1);
}

#[test]
fn committed_and_failed_responses_classify_once_without_challenge_replay() {
    let fields = headers();
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let plan = Plan::new(
        registry(),
        &mut audience,
        PATH,
        Method::Put,
        &fields,
        b"data",
    );
    for (reply, generation, phase, code) in [
        (
            Reply::Status(401),
            Rejected,
            DeliveryPhase::ResponseStarted,
            Some(401),
        ),
        (
            Reply::Status(403),
            Rejected,
            DeliveryPhase::ResponseStarted,
            Some(403),
        ),
        (
            Reply::Status(307),
            Open,
            DeliveryPhase::ResponseStarted,
            Some(307),
        ),
        (
            Reply::Status(429),
            Open,
            DeliveryPhase::ResponseStarted,
            Some(429),
        ),
        (
            Reply::AfterHead(401),
            Rejected,
            DeliveryPhase::ResponseStarted,
            Some(401),
        ),
        (
            Reply::AfterHead(503),
            Open,
            DeliveryPhase::ResponseStarted,
            Some(503),
        ),
        (Reply::Unknown, Rejected, DeliveryPhase::PossiblySent, None),
        (
            Reply::Uncommitted,
            Rejected,
            DeliveryPhase::ResponseStarted,
            None,
        ),
        (Reply::NotSent, Open, DeliveryPhase::NotSent, None),
    ] {
        let owner = plan.owner(bearer());
        let snapshot = ok(owner.snapshot(plan.scope, NOW));
        let call = plan.call(TransferAuth::registry_bearer(&snapshot));
        let mut client = Probe::new(&plan, BEARER);
        client.reply = reply;
        let mut bytes = [0xa5; 32];
        let mut meta = [0xa5; 32];
        let mut scratch = [0xa5; 16];
        let response = ResponseBuffer::new(&mut bytes, 32, &mut meta);
        let failure = ready(send(call.upload_body_async(
            &client,
            NOW,
            &mut scratch,
            response,
        )))
        .err()
        .unwrap_or_else(|| unreachable!());
        assert_eq!(failure.phase(), phase);
        assert_eq!(failure.observed_status().map(StatusCode::get), code);
        assert_eq!(owner.status().1, generation);
        assert_eq!(client.calls(), 1);
        match reply {
            Reply::Status(_) => assert!(matches!(
                failure.error(),
                TransferFailure::Response(ResponsePolicyError::UnexpectedStatus)
            )),
            Reply::Uncommitted => assert!(matches!(
                failure.error(),
                TransferFailure::Response(ResponsePolicyError::UncommittedResponse)
            )),
            _ => assert!(matches!(failure.error(), TransferFailure::Execution(_))),
        }
        assert!(
            !alloc::format!("{failure:?} {} {:?}", failure.error(), failure.error())
                .contains("fixture")
        );
        assert_eq!(bytes, [0; 32]);
        assert_eq!(meta, [0; 32]);
        assert_eq!(scratch, [0; 16]);
    }
}

#[test]
fn upload_guard_is_exclusive_until_cancelled_and_unpolled_drop_has_no_generation_effect() {
    let fields = headers();
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let plan = Plan::new(registry(), &mut audience, PATH, Method::Put, &fields, &[]);
    let mut client = Probe::new(&plan, BASIC);
    client.reply = Reply::Pending;
    for polled in [false, true] {
        let mut owner = plan.owner(product());
        let held = ok(owner.snapshot(plan.scope, NOW));
        let mut source = ok(StreamFixtureSource::new(&[b"data"]));
        let mut scratch = [0xa5; 8];
        let mut bytes = [0xa5; 16];
        let mut meta = [0xa5; 16];
        {
            let response = ResponseBuffer::new(&mut bytes, 16, &mut meta);
            let call = plan.call(TransferAuth::registry_basic(&held));
            let mut future =
                pin!(call.upload_local(&client, NOW, &mut source, &mut scratch, response));
            if polled {
                assert!(
                    future
                        .as_mut()
                        .poll(&mut Context::from_waker(Waker::noop()))
                        .is_pending()
                );
                assert_eq!(
                    owner.rotate(product(), None, NOW),
                    Err(CredentialError::Attempt(
                        CredentialAttemptError::DispatchBusy
                    ))
                );
            }
        }
        assert_eq!(owner.status().1, if polled { Rejected } else { Open });
        assert_eq!(client.calls(), usize::from(polled));
        assert_eq!(source.observations(), 0);
        assert_eq!(bytes, [0; 16]);
        assert_eq!(meta, [0; 16]);
        assert_eq!(scratch, [0; 8]);
        ok(owner.rotate(product(), None, NOW));
        assert_eq!(owner.status().1, Open);
    }
}

#[test]
fn empty_scratch_never_dispatches_and_executor_owned_framing_stays_bounded() {
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let mut plan = Plan::get(&mut audience);
    let owner = plan.owner(product());
    let held = ok(owner.snapshot(plan.scope, NOW));
    let auth = || TransferAuth::registry_basic(&held);
    let mut output = [0; 8];
    let mut outcome = StreamOutcome::new();
    let policy = |max| {
        ok(StreamPolicy::new(
            StreamKind::FiniteDownload,
            StreamFraming::ExecutorOwned,
            StreamSinkMode::Transactional,
            ok(StreamLimits::new(max, 2, 8, 16, 1)),
        ))
    };
    plan.stream = policy(4);
    let client = Probe::new(&plan, BASIC);
    for mode in 0..3 {
        let mut sink = ok(StreamFixtureSink::new(&mut output, 1));
        let call = plan.call(auth());
        let error = match mode {
            0 => call.download_blocking(&client, NOW, &mut sink, &mut [], &mut outcome),
            1 => ready(send(call.download_async(
                &client,
                NOW,
                &mut sink,
                &mut [],
                &mut outcome,
            ))),
            _ => ready(call.download_local(&client, NOW, &mut sink, &mut [], &mut outcome)),
        }
        .err()
        .unwrap_or_else(|| unreachable!());
        assert_eq!(error.phase(), DeliveryPhase::NotSent);
        assert_eq!(
            error.into_error(),
            TransferFailure::Admission(DataError::Stream)
        );
        assert_eq!(sink.aborted_with(), Some(StreamPartialState::Clean));
        assert_eq!(outcome.state(), StreamState::NotStarted);
        assert_eq!(client.calls(), 0);
    }
    exercise(&plan, &client, auth);

    plan.stream = policy(3);
    let client = Probe::new(&plan, BASIC);
    let mut scratch = [0xa5; 8];
    let mut sink = ok(StreamFixtureSink::new(&mut output, 1));
    let rejected = plan
        .call(auth())
        .download_blocking(&client, NOW, &mut sink, &mut scratch, &mut outcome)
        .err()
        .unwrap_or_else(|| unreachable!());
    assert_eq!(rejected.observed_status(), Some(StatusCode::OK));
    assert!(matches!(
        rejected.into_error(),
        TransferFailure::Execution(StreamExecutionError::Progress(_))
    ));
    assert_eq!(
        sink.aborted_with(),
        Some(StreamPartialState::RollbackRequired)
    );
    assert!(sink.bytes().is_empty());
    assert_eq!(owner.status().1, Open);
    assert_eq!(scratch, [0; 8]);
}

#[test]
fn wrong_length_sources_are_not_replayed_or_treated_as_not_sent() {
    let fields = headers();
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let plan = Plan::new(registry(), &mut audience, PATH, Method::Patch, &fields, &[]);
    for body in [b"abc".as_slice(), b"abcde"] {
        for mode in 0..3 {
            let client = Probe::new(&plan, BEARER);
            let owner = plan.owner(bearer());
            let snapshot = ok(owner.snapshot(plan.scope, NOW));
            let call = plan.call(TransferAuth::registry_bearer(&snapshot));
            let chunks = [body];
            let mut source = ok(StreamFixtureSource::new(&chunks));
            let mut scratch = [0xa5; 8];
            let mut bytes = [0xa5; 16];
            let mut meta = [0xa5; 16];
            let response = ResponseBuffer::new(&mut bytes, 16, &mut meta);
            let failure = match mode {
                0 => call.upload_blocking(&client, NOW, &mut source, &mut scratch, response),
                1 => ready(send(call.upload_async(
                    &client,
                    NOW,
                    &mut source,
                    &mut scratch,
                    response,
                ))),
                _ => ready(call.upload_local(&client, NOW, &mut source, &mut scratch, response)),
            }
            .err()
            .unwrap_or_else(|| unreachable!());
            assert_eq!(failure.phase(), DeliveryPhase::PossiblySent);
            assert_eq!(failure.observed_status(), None);
            assert!(matches!(
                failure.into_error(),
                TransferFailure::Execution(_)
            ));
            assert_eq!(owner.status().1, Rejected);
            assert_eq!(client.calls(), 1);
            assert_eq!(scratch, [0; 8]);
            assert_eq!(bytes, [0; 16]);
            assert_eq!(meta, [0; 16]);
        }
    }
}

#[test]
fn unpolled_and_rejected_downloads_abort_without_exposing_output() {
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let plan = Plan::get(&mut audience);
    let owner = plan.owner(bearer());
    let held = ok(owner.snapshot(plan.scope, NOW));
    let mut client = Probe::new(&plan, BEARER);
    client.reply = Reply::AfterHead(401);
    let mut outcome = StreamOutcome::new();
    for polled in [false, true] {
        let mut bytes = [0xa5; 8];
        let mut sink = ok(StreamFixtureSink::new(&mut bytes, 1));
        let mut scratch = [0xa5; 8];
        let call = plan.call(TransferAuth::registry_bearer(&held));
        let future = send(call.download_async(&client, NOW, &mut sink, &mut scratch, &mut outcome));
        if polled {
            let error = ready(future).err().unwrap_or_else(|| unreachable!());
            assert_eq!(error.observed_status(), StatusCode::new(401));
        } else {
            drop(future);
        }
        assert_eq!(outcome.state(), StreamState::NotStarted);
        assert_eq!(client.calls(), usize::from(polled));
        assert_eq!(sink.aborted_with(), Some(StreamPartialState::Clean));
        assert_eq!(owner.status().1, if polled { Rejected } else { Open });
        assert_eq!(scratch, [0; 8]);
    }
}
