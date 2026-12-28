use super::*;
use crate::std as test_std;
use cloud_sdk::authentication::{
    CredentialAttemptError::{DispatchBusy, GenerationRejected, StaleGeneration},
    CredentialAttemptStatus::{Open, Rejected},
};

fn replacement() -> BearerToken {
    let mut input = *b"replacement";
    ok(BearerToken::from_mut_bytes(&mut input))
}

struct PartialSource {
    reads: u8,
}

impl AsyncStreamSource for PartialSource {
    type Error = ();

    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }

    async fn read_chunk<'a>(&'a mut self, output: &'a mut [u8]) -> Result<StreamRead, ()> {
        self.reads = self.reads.saturating_add(1);
        if self.reads == 1 {
            output.get_mut(..2).ok_or(())?.copy_from_slice(b"da");
            return Ok(StreamRead::Chunk(2));
        }
        output.fill(0xa5);
        core::future::pending().await
    }
}

#[test]
fn rotation_on_another_thread_is_busy_through_partial_upload_and_drop_rejects() {
    let fields = headers();
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let plan = Plan::new(registry(), &mut audience, PATH, Method::Put, &fields, &[]);
    let client = Probe::new(&plan, BEARER);
    let mut owner = plan.owner(bearer());
    let held = ok(owner.snapshot(plan.scope, NOW));
    let competing = held.clone();
    let mut scratch = [0xa5; 8];
    let mut bytes = [0xa5; 16];
    let mut meta = [0xa5; 16];
    let mut source = PartialSource { reads: 0 };
    {
        let response = ResponseBuffer::new(&mut bytes, 16, &mut meta);
        let call = plan.call(TransferAuth::registry_bearer(&held));
        let mut future = pin!(send(call.upload_async(
            &client,
            NOW,
            &mut source,
            &mut scratch,
            response
        )));
        let mut cx = Context::from_waker(Waker::noop());
        for _ in 0..4 {
            assert!(future.as_mut().poll(&mut cx).is_pending());
        }
        test_std::thread::scope(|scope| {
            scope.spawn(|| {
                let busy = CredentialError::Attempt(DispatchBusy);
                assert_eq!(
                    owner.rotate_if_current(&competing, replacement(), None, NOW),
                    Err(busy)
                );
                assert_eq!(owner.rotate(replacement(), None, NOW), Err(busy));
                assert_eq!(owner.revoke(), Err(busy));
                assert_eq!(
                    competing.reserve_dispatch(owner.scope(), NOW).err(),
                    Some(busy)
                );
            });
        });
    }
    assert_eq!(client.calls(), 1);
    assert_eq!(source.reads, 2);
    assert_eq!(scratch, [0; 8]);
    assert_eq!(bytes, [0; 16]);
    assert_eq!(meta, [0; 16]);
    assert_eq!(owner.status(), (held.generation(), Rejected));
    assert_eq!(
        owner.rotate_if_current(&held, replacement(), None, NOW),
        Err(CredentialError::Attempt(GenerationRejected))
    );
    let fresh = ok(owner.rotate(replacement(), None, NOW));
    assert_ne!(held.generation(), fresh);
    assert_eq!(
        competing.revoke(),
        Err(CredentialError::Attempt(StaleGeneration))
    );
    assert_eq!(owner.status(), (fresh, Open));
}

#[test]
fn rotation_on_another_thread_invalidates_queued_download_before_dispatch() {
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let plan = Plan::get(&mut audience);
    let client = Probe::new(&plan, BEARER);
    let mut owner = plan.owner(bearer());
    let held = ok(owner.snapshot(plan.scope, NOW));
    let queued = held.clone();
    let call = plan.call(TransferAuth::registry_bearer(&queued));
    let mut bytes = [0xa5; 8];
    let mut scratch = [0xa5; 8];
    let mut outcome = StreamOutcome::new();
    let mut sink = ok(StreamFixtureSink::new(&mut bytes, 2));
    let pending = call.download_local(&client, NOW, &mut sink, &mut scratch, &mut outcome);
    test_std::thread::scope(|scope| {
        scope.spawn(|| {
            ok(owner.rotate_if_current(&held, replacement(), None, NOW));
        });
    });
    let failure = ready(pending).err().unwrap_or_else(|| unreachable!());
    assert_eq!(failure.phase(), DeliveryPhase::NotSent);
    assert_eq!(
        failure.into_error(),
        TransferFailure::Admission(DataError::Credential(CredentialError::Attempt(
            StaleGeneration
        )))
    );
    assert_eq!(client.calls(), 0);
    assert_eq!(outcome.state(), StreamState::NotStarted);
    assert_eq!(sink.aborted_with(), Some(StreamPartialState::Clean));
    assert_eq!(sink.writes(), 0);
    assert_eq!(scratch, [0; 8]);
    assert_eq!(
        held.revoke(),
        Err(CredentialError::Attempt(StaleGeneration))
    );

    let fresh = ok(owner.snapshot(plan.scope, NOW));
    assert_ne!(held.generation(), fresh.generation());
    let replacement_client = Probe::new(&plan, "Bearer replacement");
    exercise(&plan, &replacement_client, || {
        TransferAuth::registry_bearer(&fresh)
    });
    assert_eq!(owner.status(), (fresh.generation(), Open));
}
