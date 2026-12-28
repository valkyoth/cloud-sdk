use super::wire::{Local, Reply, Wire, ready, send};
use super::*;
use core::cell::Cell;
use core::future::Future;
use core::sync::atomic::{AtomicU32, Ordering};
use core::task::{Context, Waker};

fn read_request() -> ReadRequest<'static> {
    ok(ok(read().bind(prepared(read(), b""))).read())
}

fn assert_checked(response: CheckedResponseGuard<'_>) {
    assert_eq!(response.status(), StatusCode::OK);
    response.with_borrowed(|checked| assert_eq!(checked.body(), b"{}"));
}

#[test]
fn ordinary_read_in_all_modes() {
    let remote = Wire::new(b"", Reply::Success);
    let local = Local(Wire::new(b"", Reply::Success), Cell::new(0));
    let mut body = [1; 128];
    let mut headers = [1; 128];
    assert_checked(ok(read_request().execute_blocking(
        &remote,
        &mut body,
        &mut headers,
    )));
    assert_checked(ok(send(read_request().execute_async(
        &remote,
        &mut body,
        &mut headers,
    ))));
    assert_checked(ok(ready(read_request().execute_local_async(
        &local,
        &mut body,
        &mut headers,
    ))));
    assert_eq!(remote.calls(), 2);
    assert_eq!(local.1.get(), 1);
    body.fill(5);
    headers.fill(5);
    drop(read_request().execute_async(&remote, &mut body, &mut headers));
    assert!(body.iter().chain(&headers).all(|b| *b == 0));
    assert_eq!(remote.calls(), 2);
}

#[test]
fn checked_dispatch_in_all_modes_spends_exactly_one_authority() {
    let billable = CostIntent::MayIncurCost;
    for (mode, descriptor, approval) in [
        (0, mutation(), Approval::Mutation),
        (
            1,
            policy(OperationImpact::Destructive, CostIntent::NoKnownCost),
            Approval::Destructive,
        ),
        (
            2,
            policy(OperationImpact::ReadOnly, billable),
            Approval::BillableRead(cost()),
        ),
        (
            0,
            policy(OperationImpact::Mutation, billable),
            Approval::BillableMutation(cost()),
        ),
        (
            1,
            policy(OperationImpact::Destructive, billable),
            Approval::BillableDestructive(cost()),
        ),
    ] {
        let payload = if descriptor.method() == Method::Get {
            b"".as_slice()
        } else {
            b"payload"
        };
        let mut storage = [1; 2048];
        {
            let mut reviewed = plan(descriptor, payload, intent(approval), &mut storage);
            {
                let mut permit = ok(reviewed.authorize(time(10)));
                assert_eq!(permit.policy(), descriptor);
                assert_eq!(permit.delivery(), Delivery::Unattempted);
                let transport = Local(Wire::new(payload, Reply::Success), Cell::new(0));
                let mut body = [1; 128];
                let mut headers = [1; 128];
                let clock = || time(12);
                let attempt = ok(permit.begin(time(11)));
                let response = match mode {
                    0 => attempt.execute_blocking(&clock, &transport.0, &mut body, &mut headers),
                    1 => send(attempt.execute_async(&clock, &transport.0, &mut body, &mut headers)),
                    _ => ready(attempt.execute_local_async(
                        &clock,
                        &transport,
                        &mut body,
                        &mut headers,
                    )),
                };
                assert_checked(ok(response));
                assert_eq!(permit.delivery(), Delivery::Checked);
                assert_eq!(permit.state(), PermitState::Spent);
                assert_eq!(
                    permit.begin(time(13)).err(),
                    Some(ExecutionPermitError::Spent)
                );
                assert_eq!(transport.0.calls(), 1);
                assert!(body.iter().chain(&headers).all(|b| *b == 0));
                let pending = ok(permit.reconciliation());
                assert_eq!(
                    pending.rearm_not_applied(key(&[1; 16]), time(13)),
                    Err(ExecutionPermitError::ReplayForbidden)
                );
                ok(permit.reconciliation()).resolve(Resolution::Applied);
                assert_eq!(permit.delivery(), Delivery::Reconciled(Resolution::Applied));
            }
            assert_eq!(
                reviewed.authorize(time(12)).err(),
                Some(ExecutionPermitError::AuthorityAlreadyMinted)
            );
        }
        assert!(storage.iter().all(|b| *b == 0));
    }
}

#[test]
fn dispatch_checks_exclusive_expiry_at_poll_in_all_modes() {
    for mode in 0..3 {
        let mut storage = [0; 2048];
        let mut plan = plan(
            mutation(),
            b"body",
            intent(Approval::Mutation),
            &mut storage,
        );
        let mut permit = ok(plan.authorize(time(11)));
        let transport = Local(Wire::new(b"body", Reply::Success), Cell::new(0));
        let stamp = AtomicU32::new(19);
        let clock = || time(stamp.load(Ordering::Acquire).into());
        let mut body = [9; 128];
        let mut headers = [9; 128];
        let attempt = ok(permit.begin(time(19)));
        let result = match mode {
            0 => attempt.execute_blocking(&|| time(20), &transport.0, &mut body, &mut headers),
            1 => {
                let future = attempt.execute_async(&clock, &transport.0, &mut body, &mut headers);
                stamp.store(20, Ordering::Release);
                send(future)
            }
            _ => {
                let future =
                    attempt.execute_local_async(&clock, &transport, &mut body, &mut headers);
                stamp.store(20, Ordering::Release);
                ready(future)
            }
        };
        assert!(matches!(
            result.err().as_ref().map(PermitExecutionError::execution),
            Some(PreparedExecutionError::AuthorizationInvalid(
                ExecutionPermitError::Expired
            ))
        ));
        assert_eq!(transport.0.calls(), 0);
        assert_eq!(permit.delivery(), Delivery::Failed(DeliveryPhase::NotSent));
        assert_eq!(permit.state(), PermitState::Spent);
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
    }
}

#[test]
fn async_cancellation_is_uncertain_even_before_poll_and_erases_partial_data() {
    for (local, poll) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut storage = [0; 2048];
        let mut plan = plan(
            mutation(),
            b"payload",
            intent(Approval::Mutation),
            &mut storage,
        );
        let mut permit = ok(plan.authorize(time(10)));
        let transport = Local(Wire::new(b"payload", Reply::Pending), Cell::new(0));
        let mut body = [7; 128];
        let mut headers = [7; 128];
        let attempt = ok(permit.begin(time(11)));
        let mut context = Context::from_waker(Waker::noop());
        let clock = || time(12);
        if local {
            let mut future = core::pin::pin!(attempt.execute_local_async(
                &clock,
                &transport,
                &mut body,
                &mut headers,
            ));
            if poll {
                assert!(future.as_mut().poll(&mut context).is_pending());
            }
        } else {
            let mut future = core::pin::pin!(attempt.execute_async(
                &clock,
                &transport.0,
                &mut body,
                &mut headers,
            ));
            if poll {
                assert!(future.as_mut().poll(&mut context).is_pending());
            }
        }
        assert_eq!(transport.0.calls(), usize::from(poll));
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        assert_eq!(permit.state(), PermitState::PendingReconciliation);
        assert_eq!(
            permit.delivery(),
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        assert_eq!(
            permit.begin(time(13)).err(),
            Some(ExecutionPermitError::ReconciliationRequired)
        );
        let pending = ok(permit.reconciliation());
        assert_eq!(
            pending.rearm_not_applied(key(&[1; 16]), time(13)),
            Err(ExecutionPermitError::ReplayForbidden)
        );
        ok(permit.reconciliation()).resolve(Resolution::Partial);
        assert_eq!(permit.delivery(), Delivery::Reconciled(Resolution::Partial));
        assert_eq!(permit.state(), PermitState::Spent);
    }
}

#[test]
fn response_and_destination_failures_are_distinct() {
    for (reply, wrong_endpoint, phase) in [
        (Reply::Success, true, DeliveryPhase::NotSent),
        (Reply::InvalidMedia, false, DeliveryPhase::ResponseStarted),
        (
            Reply::UnexpectedStatus,
            false,
            DeliveryPhase::ResponseStarted,
        ),
    ] {
        let mut storage = [0; 2048];
        let mut reviewed = plan(
            mutation(),
            b"body",
            intent(Approval::Mutation),
            &mut storage,
        );
        let mut permit = ok(reviewed.authorize(time(11)));
        let mut wire = Wire::new(b"body", reply);
        if wrong_endpoint {
            wire.endpoint = ok(EndpointIdentity::new(
                EndpointScheme::Https,
                "api.scaleway.com",
                8443,
                "/",
            ));
        }
        let mut body = [7; 128];
        let mut headers = [7; 128];
        let attempt = ok(permit.begin(time(11)));
        let result = send(attempt.execute_async(&|| time(12), &wire, &mut body, &mut headers));
        let Some(error) = result.err() else {
            unreachable!("unexpected success")
        };
        match reply {
            Reply::Success => assert!(matches!(
                error.execution(),
                PreparedExecutionError::EndpointMismatch
            )),
            Reply::InvalidMedia => assert!(matches!(
                error.execution(),
                PreparedExecutionError::ResponsePolicy(_)
            )),
            Reply::UnexpectedStatus => assert!(matches!(
                error.execution(),
                PreparedExecutionError::UnexpectedStatus(StatusCode::TOO_MANY_REQUESTS)
            )),
            _ => unreachable!("invalid fixture"),
        }
        assert_eq!(wire.calls(), usize::from(!wrong_endpoint));
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        assert_eq!(permit.delivery(), Delivery::Failed(phase));
    }
}
