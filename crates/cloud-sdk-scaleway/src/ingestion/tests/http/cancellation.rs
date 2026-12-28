use super::*;
use crate::credentials::CredentialError;
use crate::std as test_std;
use cloud_sdk::authentication::{
    CredentialAttemptError::{DispatchBusy, GenerationRejected, StaleGeneration},
    CredentialAttemptStatus::{Open, Rejected},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pause {
    BeforeBody,
    FirstChunk,
    Eof,
    StagedReply,
}

impl Fixture<'_> {
    pub(super) async fn pause_at(&self, phase: Pause, bytes: &[u8]) {
        if self.pause != Some(phase) {
            return;
        }
        match phase {
            Pause::BeforeBody => assert!(bytes.is_empty()),
            Pause::FirstChunk => {
                assert!(!bytes.is_empty() && bytes.len() < self.input.len());
                assert!(self.input.starts_with(bytes));
            }
            Pause::Eof | Pause::StagedReply => assert_eq!(bytes, self.input),
        }
        assert!(!self.paused.swap(true, Ordering::Relaxed));
        core::future::pending().await
    }
}

fn replacement() -> ProductToken {
    let mut raw = *b"replacement";
    valid(ProductToken::from_mut_bytes(&mut raw))
}

fn cancel(
    future: impl Future,
    fixture: &Fixture<'_>,
    credentials: &mut Credentials<'_, ProductToken>,
    token: &CredentialSnapshot<'_, ProductToken>,
) {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..64 {
        assert!(future.as_mut().poll(&mut cx).is_pending());
        if fixture.paused.load(Ordering::Relaxed) {
            break;
        }
    }
    assert!(fixture.paused.load(Ordering::Relaxed));
    test_std::thread::scope(|threads| {
        threads.spawn(|| {
            let busy = CredentialError::Attempt(DispatchBusy);
            assert_eq!(
                credentials.rotate_if_current(
                    token,
                    replacement(),
                    credentials.lifetime(),
                    clock().0
                ),
                Err(busy)
            );
            assert_eq!(token.revoke(), Err(busy));
        });
    });
}

#[test]
fn pending_log_submission_is_exclusive_until_the_executor_returns_even_with_a_staged_reply() {
    let mut host = [0; 128];
    let source = source(Signal::Logs, &mut host);
    let format = Format::Otlp(Signal::Logs, Encoding::Json, Compression::Identity);
    for local in [false, true] {
        for phase in [
            Pause::BeforeBody,
            Pause::FirstChunk,
            Pause::Eof,
            Pause::StagedReply,
        ] {
            let mut audience = [0; 512];
            let mut credentials = owner(source, &mut audience);
            let token = valid(credentials.snapshot(credentials.scope(), clock().0));
            let mut fixture = Fixture::new(source, format, LOGS);
            fixture.pause = Some(phase);
            fixture.headers = JSON_MEDIA;
            fixture.response = b"{}";
            let mut scratch = [7; 32];
            let call = fixture.call();
            if local {
                cancel(
                    call.execute_local_async(&token, clock, &mut scratch),
                    &fixture,
                    &mut credentials,
                    &token,
                );
            } else {
                cancel(
                    call.execute_async(&token, clock, &mut scratch),
                    &fixture,
                    &mut credentials,
                    &token,
                );
            }
            assert_eq!(scratch, [0; 32]);
            assert_eq!(credentials.status(), (token.generation(), Rejected));
            let rejected = invalid(Mode::Blocking.run(&fixture, &token));
            assert_eq!(rejected.phase(), DeliveryPhase::NotSent);
            assert_eq!(
                *rejected.error(),
                Error::Credential(CredentialError::Attempt(GenerationRejected))
            );
            let fresh = valid(credentials.rotate(replacement(), credentials.lifetime(), clock().0));
            assert_eq!(
                token.revoke(),
                Err(CredentialError::Attempt(StaleGeneration))
            );
            assert_eq!(credentials.status(), (fresh, Open));
            assert_eq!(fixture.sent.load(Ordering::Relaxed), 1);
        }
    }
}
