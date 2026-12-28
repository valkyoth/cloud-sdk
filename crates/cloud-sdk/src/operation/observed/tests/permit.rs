use super::*;
#[cfg(feature = "std")]
use crate::std as test_std;
use core::cell::Cell;

const AT: fn(u64) -> PermitTimestamp = PermitTimestamp::from_seconds;

fn plan(bytes: &mut [u8]) -> CanonicalPlanFingerprint<'_, 'static, 'static> {
    let confirmation = PlanConfirmation::new(
        prepared(CHANGE),
        endpoint(),
        PlanFingerprintScope::Value(b"account"),
        PlanFingerprintScope::Absent,
        ok(PermitContext::new(b"review")),
        ok(PermitValidity::new(AT(1), AT(10))),
        ReplayPolicy::SingleAttempt,
        ok(AttemptBudget::new(1)),
        PlanChange::ChangesState,
        None,
        None,
    );
    ok(build_canonical_plan(confirmation, bytes))
}

fn dispatch<'b>(
    mode: u8,
    permit: &mut DestructivePermit<'_, '_>,
    wire: &Wire,
    time: u64,
    body: &'b mut [u8],
    headers: &'b mut [u8],
    decoded: &mut Option<Decoded>,
) -> Result<CheckedResponseGuard<'b>, PermitExecutionError<TransportFailure<()>>> {
    let attempt = ok(permit.begin(AT(2)));
    let clock = || AT(time);
    match mode {
        0 => attempt
            .execute_blocking_observed(&clock, wire, body, headers, |r| *decoded = Some(decode(r))),
        1 => send(
            attempt.execute_async_observed(&clock, wire, body, headers, |r| {
                *decoded = Some(decode(r))
            }),
        ),
        _ => {
            let now = Cell::new(AT(time));
            ready(
                attempt.execute_local_async_observed(&|| now.get(), wire, body, headers, |r| {
                    *decoded = Some(decode(r))
                }),
            )
        }
    }
}

#[test]
fn committed_failure_is_never_an_applied_permit_even_when_decoded() {
    for mode in 0..3 {
        for valid in [true, false] {
            let mut storage = [3; 2048];
            let plan = plan(&mut storage);
            let mut permit = ok(DestructivePermit::new(plan.subject(), AT(1)));
            let mut wire = Wire::new(429);
            if !valid {
                wire.fields = &[("content-type", b"text/html")];
            }
            let mut body = [1; 128];
            let mut headers = [1; 512];
            let mut decoded = None;
            let result = dispatch(
                mode,
                &mut permit,
                &wire,
                3,
                &mut body,
                &mut headers,
                &mut decoded,
            );
            let Some(error) = result.err() else {
                unreachable!("unexpected success")
            };
            assert!(matches!(
                error.execution(),
                PreparedExecutionError::UnexpectedStatus(StatusCode::TOO_MANY_REQUESTS)
            ));
            assert_eq!(
                error.execution().delivery_phase(),
                DeliveryPhase::ResponseStarted
            );
            assert!(matches!(
                error.disposition(),
                PermitDisposition::PendingReconciliation(_)
            ));
            assert_eq!(permit.state(), PermitState::PendingReconciliation);
            assert_eq!(
                permit.begin(AT(4)).err(),
                Some(ExecutionPermitError::ReconciliationRequired)
            );
            assert_eq!(wire.calls(), 1);
            assert_eq!(
                decoded,
                valid.then(|| expected(429, RequestIdPolicy::Protected))
            );
            assert!(body.iter().chain(&headers).all(|b| *b == 0));
        }
    }
}

#[test]
fn checked_204_preserves_headers_without_invoking_an_error_decoder() {
    for mode in 0..3 {
        let mut storage = [0; 2048];
        let plan = plan(&mut storage);
        let mut permit = ok(DestructivePermit::new(plan.subject(), AT(1)));
        let mut wire = Wire::new(204);
        wire.fields = &[("x-total-count", b"31"), ("x-service-field", b"ok")];
        wire.body = b"";
        let mut body = [7; 128];
        let mut headers = [7; 512];
        let mut decoded = None;
        {
            let guard = ok(dispatch(
                mode,
                &mut permit,
                &wire,
                3,
                &mut body,
                &mut headers,
                &mut decoded,
            ));
            assert_eq!(guard.status(), StatusCode::NO_CONTENT);
            assert_eq!(guard.with_headers(|h| field(h, "x-total-count")), 31);
            guard.with_borrowed(|view| assert!(view.body().is_empty()));
        }
        assert_eq!(decoded, None);
        assert_eq!(permit.state(), PermitState::Spent);
        assert_eq!(wire.calls(), 1);
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
    }
}

#[test]
fn invalid_authority_is_spent_before_transport_or_observation() {
    for mode in 0..3 {
        for time in [1, 3, 10] {
            let mut storage = [0; 2048];
            let plan = plan(&mut storage);
            let mut permit = ok(DestructivePermit::new(plan.subject(), AT(1)));
            let mut wire = Wire::new(429);
            if time == 3 {
                wire.endpoint = ok(EndpointIdentity::new(
                    EndpointScheme::Https,
                    "service.example.invalid",
                    8443,
                    "/",
                ));
            }
            let mut body = [1; 128];
            let mut headers = [1; 512];
            let mut decoded = None;
            let result = dispatch(
                mode,
                &mut permit,
                &wire,
                time,
                &mut body,
                &mut headers,
                &mut decoded,
            );
            let Some(error) = result.err() else {
                unreachable!("unexpected success")
            };
            let expected = match time {
                1 => PreparedExecutionError::AuthorizationInvalid(
                    ExecutionPermitError::ClockRollback,
                ),
                3 => PreparedExecutionError::EndpointMismatch,
                _ => PreparedExecutionError::AuthorizationInvalid(ExecutionPermitError::Expired),
            };
            assert_eq!(error.execution(), &expected);
            assert_eq!(error.execution().delivery_phase(), DeliveryPhase::NotSent);
            assert_eq!(permit.state(), PermitState::Spent);
            assert_eq!(decoded, None);
            assert_eq!(wire.calls(), 0);
            assert!(body.iter().chain(&headers).all(|b| *b == 0));
        }
    }
}

#[test]
fn dropped_futures_cannot_observe_partial_bytes_or_restore_authority() {
    for local in [false, true] {
        for poll in [false, true] {
            let mut storage = [3; 2048];
            let plan = plan(&mut storage);
            let mut permit = ok(DestructivePermit::new(plan.subject(), AT(1)));
            let mut wire = Wire::new(503);
            wire.behavior = Behavior::Pending;
            let mut body = [1; 128];
            let mut headers = [1; 512];
            let mut called = false;
            let mut cx = Context::from_waker(Waker::noop());
            let clock = || AT(3);
            let attempt = ok(permit.begin(AT(2)));
            if local {
                let mut future = core::pin::pin!(attempt.execute_local_async_observed(
                    &clock,
                    &wire,
                    &mut body,
                    &mut headers,
                    |_| called = true
                ));
                if poll {
                    assert!(future.as_mut().poll(&mut cx).is_pending());
                }
            } else {
                let mut future = core::pin::pin!(attempt.execute_async_observed(
                    &clock,
                    &wire,
                    &mut body,
                    &mut headers,
                    |_| called = true
                ));
                if poll {
                    assert!(future.as_mut().poll(&mut cx).is_pending());
                }
            }
            assert!(!called);
            assert_eq!(permit.state(), PermitState::PendingReconciliation);
            assert_eq!(wire.calls(), usize::from(poll));
            assert!(body.iter().chain(&headers).all(|b| *b == 0));
        }
    }
}

#[test]
fn shared_authority_cannot_be_reentered_by_an_error_decoder() {
    let mut storage = [3; 2048];
    let plan = plan(&mut storage);
    let mut shared = SharedPermitState::new();
    let permit = ok(SharedDestructivePermit::new(
        &mut shared,
        plan.subject(),
        AT(1),
    ));
    let peer = permit.clone();
    let attempt = ok(permit.begin(AT(2)));
    let wire = Wire::new(503);
    let mut body = [1; 128];
    let mut headers = [1; 512];
    let mut decoded = None;
    let result =
        attempt.execute_blocking_observed(&|| AT(3), &wire, &mut body, &mut headers, |view| {
            assert_eq!(peer.state(), PermitState::InFlight);
            assert_eq!(
                peer.begin(AT(3)).err(),
                Some(ExecutionPermitError::AttemptInFlight)
            );
            decoded = Some(decode(view));
        });
    assert!(matches!(
        result.err().map(|error| error.disposition()),
        Some(PermitDisposition::PendingReconciliation(_))
    ));
    assert_eq!(decoded, Some(expected(503, RequestIdPolicy::Protected)));
    assert_eq!(peer.state(), PermitState::PendingReconciliation);
    assert_eq!(
        peer.begin(AT(4)).err(),
        Some(ExecutionPermitError::ReconciliationRequired)
    );
    assert_eq!(wire.calls(), 1);
    assert!(body.iter().chain(&headers).all(|b| *b == 0));
}

#[test]
fn queued_observed_attempts_sample_the_clock_at_first_poll() {
    use core::sync::atomic::{AtomicU32, Ordering};
    for local in [false, true] {
        let mut storage = [3; 2048];
        let plan = plan(&mut storage);
        let mut permit = ok(DestructivePermit::new(plan.subject(), AT(1)));
        let attempt = ok(permit.begin(AT(2)));
        let wire = Wire::new(429);
        let mut body = [1; 128];
        let mut headers = [1; 512];
        let mut called = false;
        let stamp = AtomicU32::new(9);
        let clock = || AT(stamp.load(Ordering::Acquire).into());
        let result = if local {
            let queued = attempt.execute_local_async_observed(
                &clock,
                &wire,
                &mut body,
                &mut headers,
                |_| called = true,
            );
            stamp.store(10, Ordering::Release);
            ready(queued)
        } else {
            let queued =
                attempt.execute_async_observed(&clock, &wire, &mut body, &mut headers, |_| {
                    called = true
                });
            stamp.store(10, Ordering::Release);
            send(queued)
        };
        assert!(matches!(
            result.err().as_ref().map(PermitExecutionError::execution),
            Some(PreparedExecutionError::AuthorizationInvalid(
                ExecutionPermitError::Expired
            ))
        ));
        assert_eq!(permit.state(), PermitState::Spent);
        assert_eq!(wire.calls(), 0);
        assert!(!called);
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
    }
}

#[cfg(feature = "std")]
#[test]
fn unwinding_decoder_clears_storage_and_preserves_uncertainty() {
    use test_std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
    let mut storage = [3; 2048];
    let plan = plan(&mut storage);
    let mut permit = ok(DestructivePermit::new(plan.subject(), AT(1)));
    let wire = Wire::new(503);
    let mut body = [1; 128];
    let mut headers = [1; 512];
    let attempt = ok(permit.begin(AT(2)));
    let failed = catch_unwind(AssertUnwindSafe(|| {
        let _ =
            attempt.execute_blocking_observed(&|| AT(3), &wire, &mut body, &mut headers, |_| {
                resume_unwind(test_std::boxed::Box::new("decoder stopped"))
            });
    }));
    assert!(failed.is_err());
    assert_eq!(permit.state(), PermitState::PendingReconciliation);
    assert!(body.iter().chain(&headers).all(|b| *b == 0));
}
