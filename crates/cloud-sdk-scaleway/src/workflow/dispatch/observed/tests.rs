use crate::SCALEWAY_PROVIDER_ID;
use crate::progress::{
    PageObservation, PageScope, ProgressError, RateHeaders, RateMetadata, RateScope,
};
use crate::workflow::{
    Approval, BoundOperation, Confirmation, Delivery, OperationPolicy, RemoteState, WorkflowScope,
};
use cloud_sdk::authentication::{
    AsyncAuthenticatedTransport, AuthenticatedRequest, AuthenticationScopePolicy,
    BlockingAuthenticatedTransport, ScopeRequirement, ScopeValue,
};
use cloud_sdk::operation::*;
use cloud_sdk::rate_limit::{DelaySeconds, RetryAfter, RetryAfterError, WallClockTimestamp};
use cloud_sdk::transport::{
    AsyncResponseStaging, BoundTransport, DeliveryPhase, EndpointIdentity, EndpointIdentityError,
    EndpointPolicy, EndpointScheme, HeaderName, HeaderSensitivity, MediaType, RawResponsePolicy,
    RequestTarget, ResponseCompletion, ResponseHeaders, ResponseMediaPolicy, ResponseMetadata,
    ResponseWriter, StatusCode, TransportFailure, TransportRequest, TransportResponse,
};
use cloud_sdk::{Method, operation_id, service_id};
use core::future::Future;
use core::task::{Context, Poll, Waker};

fn ok<T, E>(value: Result<T, E>) -> T {
    value.unwrap_or_else(|_| unreachable!("invalid fixture"))
}

fn ready<F: Future>(future: F) -> F::Output {
    let mut future = core::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => unreachable!("fixture unexpectedly pending"),
    }
}

fn send<F: Future + Send>(future: F) -> F::Output {
    ready(future)
}

fn endpoint() -> EndpointIdentity<'static> {
    ok(EndpointIdentity::new(
        EndpointScheme::Https,
        "api.scaleway.com",
        443,
        "/",
    ))
}

fn identity() -> ScopeValue<'static> {
    ok(ScopeValue::new("fixture"))
}

fn operation(read: bool) -> BoundOperation<'static> {
    use ScopeRequirement::Forbidden;
    let (method, impact, semantics) = if read {
        (
            Method::Get,
            OperationImpact::ReadOnly,
            RequestSemantics::Safe,
        )
    } else {
        (
            Method::Put,
            OperationImpact::Mutation,
            RequestSemantics::Idempotent,
        )
    };
    let metadata = ok(OperationMetadata::new(
        impact,
        semantics,
        RetryEligibility::Never,
        CostIntent::NoKnownCost,
        RequestIdPolicy::Discard,
    ));
    let policy = OperationPolicy::new(
        service_id!("compute"),
        operation_id!("resource"),
        method,
        metadata,
    );
    let names = [
        "content-type",
        "retry-after",
        "x-total-count",
        "link",
        "location",
    ]
    .map(|name| ok(HeaderName::new(name)));
    let response = ok(ResponsePolicy::new(
        &[StatusCode::NO_CONTENT],
        ContentTypePolicy::Forbidden,
        ResponseBodyPolicy::Forbidden,
        0,
    ));
    let raw = ok(RawResponsePolicy::new(
        0,
        64,
        ResponseMediaPolicy::Forbidden,
        ResponseMediaPolicy::Required(&[MediaType::JSON]),
        &names,
        0,
    ));
    let prepared = ok(PreparedRequest::new(
        TransportRequest::new(method, ok(RequestTarget::new("/resource"))),
        ProviderService::new(
            SCALEWAY_PROVIDER_ID,
            policy.service(),
            EndpointPolicy::fixed(endpoint()),
        ),
        metadata,
        response,
        AuthenticationScopePolicy::new(
            Forbidden, Forbidden, Forbidden, Forbidden, Forbidden, Forbidden,
        ),
        raw,
        RequestBodySensitivity::Public,
    ))
    .with_operation_id(policy.operation());
    ok(policy.bind(prepared))
}

struct Wire(StatusCode, &'static str);

impl Wire {
    fn body(&self, out: &mut [u8]) -> usize {
        if self.0 == StatusCode::NO_CONTENT {
            return 0;
        }
        let [a, b, ..] = out else {
            unreachable!("short buffer")
        };
        *a = b'{';
        *b = b'}';
        2
    }

    fn fields(&self, headers: &mut ResponseHeaders<'_>) {
        if self.0 == StatusCode::NO_CONTENT {
            ok(headers.try_push("x-total-count", b"0", HeaderSensitivity::Public));
            ok(headers.try_push(self.1, b"/untrusted", HeaderSensitivity::Sensitive));
        } else {
            ok(headers.try_push(
                "content-type",
                b"application/json",
                HeaderSensitivity::Public,
            ));
            ok(headers.try_push("retry-after", self.1.as_bytes(), HeaderSensitivity::Public));
        }
    }
}

impl BoundTransport for Wire {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        Ok(endpoint())
    }
}

impl BlockingAuthenticatedTransport for Wire {
    type Error = TransportFailure<()>;

    fn send_authenticated(
        &self,
        _: AuthenticatedRequest<'_, '_>,
        response: &mut ResponseWriter<'_>,
    ) -> Result<(), Self::Error> {
        let mut attempt = ok(response.begin_attempt());
        let len = self.body(ok(attempt.body_mut()));
        self.fields(ok(attempt.headers_mut()));
        ok(attempt.commit(self.0, len, ResponseMetadata::EMPTY));
        Ok(())
    }
}

impl AsyncAuthenticatedTransport for Wire {
    type Error = TransportFailure<()>;

    async fn send_authenticated<'t, 'r, 'p, 'w, 'b>(
        &'t self,
        _: AuthenticatedRequest<'r, 'p>,
        mut response: AsyncResponseStaging<'w, 'b>,
    ) -> Result<ResponseCompletion, Self::Error>
    where
        't: 'w,
        'r: 'w,
        'p: 'w,
        'b: 'w,
    {
        let len = self.body(ok(response.body_mut()));
        self.fields(ok(response.headers_mut()));
        Ok(ResponseCompletion::new(
            self.0,
            len,
            ResponseMetadata::EMPTY,
        ))
    }
}

fn scope() -> RateScope<'static> {
    RateScope::new(service_id!("compute"), identity())
}

#[derive(Debug, Eq, PartialEq)]
struct Throttled {
    status: StatusCode,
    delay: Option<RetryAfter>,
}

fn decode(view: TransportResponse<'_, '_>) -> Result<Throttled, ProgressError> {
    assert_eq!(view.body(), b"{}");
    let metadata = RateMetadata::from_headers(
        scope(),
        RateHeaders::RetryAfterOnly,
        view.headers(),
        WallClockTimestamp::new(5),
    )?;
    Ok(Throttled {
        status: view.status(),
        delay: metadata.retry_after(),
    })
}

const BUSY: StatusCode = StatusCode::TOO_MANY_REQUESTS;

#[test]
fn read_errors_preserve_provider_rate_metadata_and_decode_failures_in_all_modes() {
    for mode in 0..3 {
        for retry in ["2", "invalid"] {
            let wire = Wire(BUSY, retry);
            let request = ok(operation(true).read());
            let mut body = [1; 64];
            let mut headers = [1; 256];
            let mut decoded = None;
            let result = match mode {
                0 => request.execute_blocking_observed(&wire, &mut body, &mut headers, |v| {
                    decoded = Some(decode(v))
                }),
                1 => send(
                    request.execute_async_observed(&wire, &mut body, &mut headers, |v| {
                        decoded = Some(decode(v))
                    }),
                ),
                _ => ready(request.execute_local_async_observed(
                    &wire,
                    &mut body,
                    &mut headers,
                    |v| decoded = Some(decode(v)),
                )),
            };
            assert!(matches!(
                result.err(),
                Some(PreparedExecutionError::UnexpectedStatus(BUSY))
            ));
            let expected = if retry == "2" {
                Ok(Throttled {
                    status: BUSY,
                    delay: Some(RetryAfter::Delay(DelaySeconds::new(2))),
                })
            } else {
                Err(ProgressError::RetryAfter(RetryAfterError::InvalidSyntax))
            };
            assert_eq!(decoded, Some(expected));
            assert!(body.iter().chain(&headers).all(|b| *b == 0));
        }
    }
}

#[test]
fn observed_failure_never_counts_as_checked_or_proves_non_delivery() {
    let time = PermitTimestamp::from_seconds;
    for mode in 0..3 {
        let wire = Wire(BUSY, "2");
        let confirmation = Confirmation::new(
            ok(WorkflowScope::new(endpoint(), identity())),
            ok(PermitContext::new(b"context")),
            ok(PermitValidity::new(time(1), time(10))),
            Approval::Mutation,
            RemoteState::Satisfied,
        );
        let mut storage = [0; 2048];
        let mut plan = ok(ok(operation(false).confirm(confirmation)).exact(&mut storage));
        let mut permit = ok(plan.authorize(time(2)));
        let attempt = ok(permit.begin(time(3)));
        let clock = || time(4);
        let mut body = [1; 64];
        let mut headers = [1; 256];
        let mut decoded = None;
        let result = match mode {
            0 => attempt.execute_blocking_observed(&clock, &wire, &mut body, &mut headers, |v| {
                decoded = Some(decode(v))
            }),
            1 => {
                send(
                    attempt.execute_async_observed(&clock, &wire, &mut body, &mut headers, |v| {
                        decoded = Some(decode(v))
                    }),
                )
            }
            _ => ready(attempt.execute_local_async_observed(
                &clock,
                &wire,
                &mut body,
                &mut headers,
                |v| decoded = Some(decode(v)),
            )),
        };
        assert!(matches!(
            result.err().as_ref().map(PermitExecutionError::execution),
            Some(PreparedExecutionError::UnexpectedStatus(BUSY))
        ));
        assert_eq!(
            decoded,
            Some(Ok(Throttled {
                status: BUSY,
                delay: Some(RetryAfter::Delay(DelaySeconds::new(2)))
            }))
        );
        assert_eq!(permit.state(), PermitState::PendingReconciliation);
        assert_eq!(
            permit.delivery(),
            Delivery::Failed(DeliveryPhase::ResponseStarted)
        );
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
    }
}

#[test]
fn checked_success_keeps_untrusted_continuations_visible_to_progress_policy() {
    let page = ok(PageScope::new(
        scope(),
        operation_id!("resource"),
        endpoint(),
        identity(),
    ));
    for name in ["link", "location"] {
        let wire = Wire(StatusCode::NO_CONTENT, name);
        let mut body = [1; 64];
        let mut headers = [1; 256];
        let checked = ok(ok(operation(true).read()).execute_blocking_observed(
            &wire,
            &mut body,
            &mut headers,
            |_| unreachable!("not a provider error"),
        ));
        let rejected = checked.with_headers(|h| {
            assert!(h.get("X-Total-Count").is_some());
            PageObservation::new(page, 0, 0, Some(0), h).err()
        });
        assert_eq!(rejected, Some(ProgressError::UnexpectedLink));
    }
}
