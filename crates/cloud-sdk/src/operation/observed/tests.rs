use crate::authentication::{AuthenticationScopePolicy, ScopeRequirement};
use crate::operation::*;
use crate::rate_limit::RateLimit;
use crate::transport::{
    DeliveryClassified, DeliveryPhase, EndpointIdentity, EndpointPolicy, EndpointScheme,
    HeaderName, MediaType, RawResponsePolicy, RequestTarget, ResponseHeaders, ResponseMediaPolicy,
    ResponseWriterError, StatusCode, TransportFailure, TransportRequest, TransportResponse,
};
use crate::{Method, operation_id, provider_id, service_id};
use core::future::Future;
use core::task::{Context, Poll, Waker};

mod admission;
mod permit;
mod read;
mod wire;
use wire::{Behavior, Wire};

const JSON: ResponseMediaPolicy<'static> = ResponseMediaPolicy::Required(&[MediaType::JSON]);
const FAILURE: &[u8] = br#"{"code":"busy"}"#;
const FIELDS: &[(&str, &[u8])] = &[
    ("Content-Type", b"application/json; charset=utf-8"),
    ("X-Request-ID", b"protected-identifier"),
    ("X-Total-Count", b"31"),
    ("Retry-After", b"7"),
    ("Link", b"</unexpected>; rel=next"),
    ("Location", b"/unexpected"),
    ("X-Service-Field", b"provider-specific"),
];

fn ok<T, E>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|_| unreachable!("invalid fixture"))
}

fn status(code: u16) -> StatusCode {
    StatusCode::new(code).unwrap_or_else(|| unreachable!("invalid status fixture"))
}

fn ready<F: Future>(future: F) -> F::Output {
    let mut future = core::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => unreachable!("unexpectedly pending fixture"),
    }
}

fn send<F: Future + Send>(future: F) -> F::Output {
    ready(future)
}

fn endpoint() -> EndpointIdentity<'static> {
    ok(EndpointIdentity::new(
        EndpointScheme::Https,
        "service.example.invalid",
        443,
        "/",
    ))
}

#[derive(Clone, Copy)]
struct Profile {
    method: Method,
    id: RequestIdPolicy,
    no_content: bool,
    error_limit: usize,
    error_media: ResponseMediaPolicy<'static>,
}

const READ: Profile = Profile {
    method: Method::Get,
    id: RequestIdPolicy::Protected,
    no_content: true,
    error_limit: 64,
    error_media: JSON,
};

const CHANGE: Profile = Profile {
    method: Method::Delete,
    ..READ
};

fn prepared(profile: Profile) -> PreparedRequest<'static> {
    let (impact, semantics) = if profile.method == Method::Delete {
        (OperationImpact::Destructive, RequestSemantics::Idempotent)
    } else {
        (OperationImpact::ReadOnly, RequestSemantics::Safe)
    };
    let metadata = ok(OperationMetadata::new(
        impact,
        semantics,
        RetryEligibility::Never,
        CostIntent::NoKnownCost,
        profile.id,
    ));
    let service = ProviderService::new(
        provider_id!("example"),
        service_id!("compute"),
        EndpointPolicy::fixed(endpoint()),
    );
    let (policy, limit, media) = if profile.no_content {
        (
            ok(ResponsePolicy::new(
                &[StatusCode::NO_CONTENT],
                ContentTypePolicy::Forbidden,
                ResponseBodyPolicy::Forbidden,
                0,
            )),
            0,
            ResponseMediaPolicy::Forbidden,
        )
    } else {
        (
            ok(ResponsePolicy::new(
                &[StatusCode::OK],
                ContentTypePolicy::Required(&[MediaType::JSON]),
                ResponseBodyPolicy::Required,
                128,
            )),
            128,
            JSON,
        )
    };
    let headers = [
        "content-type",
        "x-request-id",
        "x-total-count",
        "retry-after",
        "link",
        "location",
        "x-service-field",
    ]
    .map(|name| ok(HeaderName::new(name)));
    let raw = ok(RawResponsePolicy::new(
        limit,
        profile.error_limit,
        media,
        profile.error_media,
        &headers,
        0,
    ));
    use ScopeRequirement::Forbidden;
    let auth = AuthenticationScopePolicy::new(
        Forbidden, Forbidden, Forbidden, Forbidden, Forbidden, Forbidden,
    );
    ok(PreparedRequest::new(
        TransportRequest::new(profile.method, ok(RequestTarget::new("/resource"))),
        service,
        metadata,
        policy,
        auth,
        raw,
        RequestBodySensitivity::Public,
    ))
    .with_operation_id(operation_id!("inspect_response"))
}

#[derive(Debug, Eq, PartialEq)]
struct Decoded {
    status: u16,
    retry_seconds: u64,
    count: u64,
    protected_id: bool,
    busy: bool,
}

fn field(headers: &ResponseHeaders<'_>, name: &str) -> u64 {
    let value = headers
        .get(name)
        .unwrap_or_else(|| unreachable!("missing fixture header"));
    ok(ok(core::str::from_utf8(value.value())).parse())
}

fn decode(response: TransportResponse<'_, '_>) -> Decoded {
    let headers = response.headers();
    assert!(headers.get("x-request-id").is_none());
    assert!(headers.get("link").is_some());
    assert!(headers.get("location").is_some());
    assert!(
        headers
            .get("x-service-field")
            .is_some_and(|h| h.value() == b"provider-specific")
    );
    assert!(ok(response.content_type()).is_some_and(|media| media.matches(MediaType::JSON)));
    assert_eq!(response.rate_limit(), Some(ok(RateLimit::new(10, 0, 100))));
    Decoded {
        status: response.status().get(),
        retry_seconds: field(headers, "retry-after"),
        count: field(headers, "x-total-count"),
        protected_id: response.with_request_id(|value| value == Some(b"protected-identifier")),
        busy: response.body() == FAILURE,
    }
}

fn expected(code: u16, policy: RequestIdPolicy) -> Decoded {
    Decoded {
        status: code,
        retry_seconds: 7,
        count: 31,
        protected_id: policy != RequestIdPolicy::Discard,
        busy: true,
    }
}
