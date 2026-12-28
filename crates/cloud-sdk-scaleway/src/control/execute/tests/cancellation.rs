use super::*;
use cloud_sdk::authentication::{
    AsyncAuthenticatedTransport, AuthenticatedRequest, ScopeRequirement, ScopeValue,
};
use cloud_sdk::transport::{
    AsyncResponseStaging, BoundTransport, EndpointIdentity, EndpointIdentityError,
    ResponseCompletion, ResponseMediaPolicy, TransportFailure,
};
use core::cell::Cell;
use core::sync::atomic::{AtomicU32, Ordering};

struct Stalled(AtomicU32);

impl BoundTransport for Stalled {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        Ok(destination().identity())
    }
}

impl AsyncAuthenticatedTransport for Stalled {
    type Error = TransportFailure<()>;

    async fn send_authenticated<'t, 'r, 'p, 'w, 'b>(
        &'t self,
        request: AuthenticatedRequest<'r, 'p>,
        mut response: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Self::Error>
    where
        't: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        self.0.fetch_add(1, Ordering::AcqRel);
        let auth = request.policy();
        assert_eq!(
            auth.account_requirement(),
            ScopeRequirement::Required(ok(ScopeValue::new(ORG)))
        );
        assert_eq!(
            auth.tenant_requirement(),
            ScopeRequirement::Required(ok(ScopeValue::new(PROJECT)))
        );
        let raw = request.response_policy();
        assert_eq!(raw.body_limit(StatusCode::NO_CONTENT), 0);
        assert_eq!(
            raw.body_limit(StatusCode::TOO_MANY_REQUESTS),
            MAX_ERROR_BYTES
        );
        assert_eq!(
            raw.media_policy(StatusCode::NO_CONTENT),
            ResponseMediaPolicy::Forbidden
        );
        for name in [
            "retry-after",
            "x-total-count",
            "link",
            "location",
            "content-type",
            "x-request-id",
        ] {
            assert!(raw.admits_header(name));
        }
        assert!(!raw.admits_header("set-cookie"));
        assert!(
            request
                .transport_request()
                .headers()
                .get("x-auth-token")
                .is_none()
        );
        ok(response.body_mut()).fill(0x55);
        header(ok(response.headers_mut()), "X-Request-ID", b"uncommitted");
        core::future::pending().await
    }
}

fn stalled() -> ControlClient<'static, Stalled> {
    ok(ControlClient::with_trusted_transport(
        route(),
        account(),
        Stalled(AtomicU32::new(0)),
    ))
}

#[test]
fn async_cancellation_is_conservative_and_never_rearms_authority() {
    for (local, poll) in [(true, true), (true, false), (false, true), (false, false)] {
        for risk in [Risk::Read, Risk::BillableDestructive] {
            let client = stalled();
            let mut storage = PlanStorage::new();
            let mut plan = ok(call(risk, Success::Empty204).plan(decision(risk), &mut storage));
            let mut run = ok(plan.authorize(AT(1)));
            let mut body = [1; 128];
            let mut headers = [1; 128];
            let mut cx = Context::from_waker(Waker::noop());
            let clock = || AT(2);
            if local {
                let stamp = Cell::new(AT(2));
                let local_clock = || stamp.get();
                let mut future = core::pin::pin!(run.execute_local_async(
                    &client,
                    &local_clock,
                    WALL,
                    &mut body,
                    &mut headers
                ));
                if poll {
                    assert!(future.as_mut().poll(&mut cx).is_pending());
                }
            } else {
                let mut future = core::pin::pin!(run.execute_async(
                    &client,
                    &clock,
                    WALL,
                    &mut body,
                    &mut headers
                ));
                if poll {
                    assert!(future.as_mut().poll(&mut cx).is_pending());
                }
            }
            assert_eq!(client.transport.0.load(Ordering::Acquire), u32::from(poll));
            assert!(body.iter().chain(&headers).all(|b| *b == 0));
            assert_eq!(
                run.delivery(),
                Delivery::Failed(DeliveryPhase::PossiblySent)
            );
            if risk == Risk::Read {
                assert_eq!(
                    run.reconcile(Resolution::Applied),
                    Err(ExecutionPermitError::ReconciliationRequired)
                );
            } else {
                ok(run.reconcile(Resolution::Partial));
                assert_eq!(run.delivery(), Delivery::Reconciled(Resolution::Partial));
            }
            assert!(matches!(
                send(run.execute_async(&client, &clock, WALL, &mut body, &mut headers)),
                Err(ExecuteError::Authorization(ExecutionPermitError::Spent))
            ));
        }
    }
}

#[test]
fn queued_authority_rechecks_expiry_and_rollback_at_first_poll() {
    for time in [1, 10] {
        let client = stalled();
        let mut storage = PlanStorage::new();
        let mut plan =
            ok(call(Risk::Mutation, Success::Empty204)
                .plan(decision(Risk::Mutation), &mut storage));
        let mut run = ok(plan.authorize(AT(2)));
        let mut body = [1; 128];
        let mut headers = [1; 128];
        let stamp = AtomicU32::new(3);
        let clock = || AT(stamp.load(Ordering::Acquire).into());
        let queued = run.execute_async(&client, &clock, WALL, &mut body, &mut headers);
        stamp.store(time, Ordering::Release);
        let error = send(queued).err();
        let expected = if time == 1 {
            ExecutionPermitError::ClockRollback
        } else {
            ExecutionPermitError::Expired
        };
        assert!(matches!(error.as_ref().and_then(ExecuteError::execution),
            Some(PreparedExecutionError::AuthorizationInvalid(issue)) if *issue == expected));
        assert_eq!(run.delivery(), Delivery::Failed(DeliveryPhase::NotSent));
        assert_eq!(client.transport.0.load(Ordering::Acquire), 0);
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
    }
}
