use super::*;
use crate::cost::tests::{Clock, review};
use cloud_sdk::{
    authentication::CredentialAttemptStatus,
    operation::ExecutionPermitError::{self, Expired, NotYetValid},
};

fn rejected(result: Result<Receipt, Failure>, expected: ExecutionPermitError) {
    let failure = invalid(result);
    assert_eq!(failure.phase(), DeliveryPhase::NotSent);
    assert_eq!(failure.observed_status(), None);
    assert_eq!(*failure.error(), Error::Cost(expected));
}

#[test]
fn rejected_review_releases_the_same_generation_without_uploading() {
    let mut host = [0; 128];
    let source = source(Signal::Logs, &mut host);
    let mut audience = [0; 512];
    let credentials = owner(source, &mut audience);
    let token = valid(credentials.snapshot(credentials.scope(), clock().0));
    for mode in MODES {
        let mut fixture = Fixture::new(source, Format::LokiJson(Compression::Identity), LOKI);
        fixture.status = 204;
        for (now, error) in [(9, NotYetValid), (20, Expired)] {
            let permit_clock = Clock::default();
            permit_clock.time.store(now, Ordering::Relaxed);
            let call = fixture
                .proposal()
                .confirm_mutation_and_cost(review(&permit_clock));
            let mut scratch = [7; 9];
            let result = match mode {
                Mode::Blocking => call.execute_blocking(&token, clock, &mut scratch),
                Mode::Send => complete(call.execute_async(&token, clock, &mut scratch)),
                Mode::Local => complete(call.execute_local_async(&token, clock, &mut scratch)),
            };
            rejected(result, error);
            assert_eq!(scratch, [0; 9]);
            assert_eq!(permit_clock.samples.load(Ordering::Relaxed), 1);
            assert_eq!(fixture.sent.load(Ordering::Relaxed), 0);
            assert_eq!(
                credentials.status(),
                (token.generation(), CredentialAttemptStatus::Open)
            );
        }
        // A newly reviewed batch at the inclusive start time still works.
        let receipt = valid(mode.run(&fixture, &token));
        assert_eq!(receipt.acceptance, Acceptance::Acknowledged);
        assert_eq!(fixture.sent.load(Ordering::Relaxed), 1);
    }
}

fn pending(
    future: impl Future<Output = Result<Receipt, Failure>>,
    permit_clock: &Clock,
    cancel: bool,
) {
    assert_eq!(permit_clock.samples.load(Ordering::Relaxed), 0);
    permit_clock.time.store(20, Ordering::Relaxed);
    if !cancel {
        rejected(complete(future), Expired);
    }
}

#[test]
fn cost_clock_is_sampled_at_dispatch_only() {
    let mut host = [0; 128];
    let source = source(Signal::Logs, &mut host);
    let mut audience = [0; 512];
    let credentials = owner(source, &mut audience);
    let token = valid(credentials.snapshot(credentials.scope(), clock().0));
    let fixture = Fixture::new(source, Format::LokiJson(Compression::Gzip), LOKI);
    for local in [false, true] {
        for cancel in [true, false] {
            let permit_clock = Clock::default();
            permit_clock.time.store(19, Ordering::Relaxed);
            let mut scratch = [7; 9];
            let call = fixture
                .proposal()
                .confirm_mutation_and_cost(review(&permit_clock));
            if local {
                pending(
                    call.execute_local_async(&token, clock, &mut scratch),
                    &permit_clock,
                    cancel,
                );
            } else {
                pending(
                    call.execute_async(&token, clock, &mut scratch),
                    &permit_clock,
                    cancel,
                );
            }
            assert_eq!(
                permit_clock.samples.load(Ordering::Relaxed),
                usize::from(!cancel)
            );
            assert_eq!(scratch, [0; 9]);
            assert_eq!(fixture.sent.load(Ordering::Relaxed), 0);
            assert_eq!(
                credentials.status(),
                (token.generation(), CredentialAttemptStatus::Open)
            );
        }
    }
}
