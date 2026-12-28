use std::format;
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use cloud_sdk::authentication::{AuthenticationScopePolicy, ScopeRequirement};
use cloud_sdk::operation::{
    ContentTypePolicy, CostIntent, OperationImpact, OperationMetadata, PreparedExecutionError,
    PreparedRequest, ProviderService, RequestBodySensitivity, RequestIdPolicy, RequestSemantics,
    ResponseBodyPolicy, ResponsePolicy, RetryEligibility,
};
use cloud_sdk::transport::{
    EndpointIdentity, EndpointPolicy, HeaderSensitivity, MediaType, RawResponsePolicy,
    RequestTarget, ResponseMediaPolicy, StatusCode,
};
use cloud_sdk::{Method, ProviderId, ServiceId};

use super::*;
use crate::shared::{
    BuildError, CustomEndpointAcknowledgement, RawHttpError, RequestTimeouts, UserAgent,
};
use crate::test_server::{self, TestServer};

#[cfg(feature = "async-rustls")]
mod asynchronous;
#[cfg(any(feature = "blocking-rustls", feature = "blocking-rustls-webpki-roots"))]
mod blocking;

const PROVIDER: ProviderId = cloud_sdk::provider_id!("example");
const SERVICE: ServiceId = cloud_sdk::service_id!("control");
const NAME: &str = "X-Auth-Token";
const ORIGINAL: &str = "Fixture-A.1";
const REPLACEMENT: &str = "Fixture-B.2";
const WAIT: Duration = Duration::from_secs(5);
type Failure = PreparedExecutionError<AuthenticatedTransportFailure>;

fn ok<T, E: fmt::Debug>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| unreachable!("fixture failed: {error:?}"))
}

fn https(url: &str) -> HttpsEndpoint {
    ok(HttpsEndpoint::new_custom(
        url,
        CustomEndpointAcknowledgement::trusted_operator_configuration(),
    ))
}

fn token(value: &str) -> NamedHeaderToken {
    ok(NamedHeaderToken::from_bytes(value.as_bytes()))
}

fn observed(value: &str, drops: &Arc<AtomicUsize>) -> NamedHeaderToken {
    let mut token = token(value);
    token.0.observe_drop(Arc::clone(drops));
    token
}

fn credential(endpoint: &HttpsEndpoint, token: NamedHeaderToken) -> NamedHeaderCredential {
    ok(NamedHeaderCredential::new(
        NAME,
        token,
        NamedHeaderCredentialScope::new(PROVIDER, SERVICE, endpoint.clone()),
    ))
}

fn agent() -> UserAgent {
    ok(UserAgent::new("named-header-test/1"))
}

fn timeouts(total: Duration) -> RequestTimeouts {
    ok(RequestTimeouts::new(total, total))
}

fn policy(endpoint: EndpointIdentity<'_>) -> AuthenticationScopePolicy<'_> {
    use ScopeRequirement::{Forbidden, Required};
    AuthenticationScopePolicy::new(
        Required(PROVIDER),
        Required(SERVICE),
        Required(endpoint),
        Forbidden,
        Forbidden,
        Forbidden,
    )
}

fn target() -> TransportRequest<'static> {
    TransportRequest::new(Method::Get, ok(RequestTarget::new("/items?page=1")))
}

fn prepared<'a>(
    endpoint: EndpointIdentity<'a>,
    request: TransportRequest<'a>,
    policy: AuthenticationScopePolicy<'a>,
) -> PreparedRequest<'a> {
    let metadata = ok(OperationMetadata::new(
        OperationImpact::ReadOnly,
        RequestSemantics::Safe,
        RetryEligibility::Never,
        CostIntent::NoKnownCost,
        RequestIdPolicy::Discard,
    ));
    let response = ok(ResponsePolicy::new(
        &[StatusCode::OK],
        ContentTypePolicy::Optional(&[MediaType::JSON]),
        ResponseBodyPolicy::Required,
        128,
    ));
    let media = ResponseMediaPolicy::Optional(&[MediaType::JSON]);
    let raw = ok(RawResponsePolicy::new(
        128,
        128,
        media,
        media,
        &[ok(HeaderName::new("content-type"))],
        2,
    ));
    ok(PreparedRequest::new(
        request,
        ProviderService::new(PROVIDER, SERVICE, EndpointPolicy::fixed(endpoint)),
        metadata,
        response,
        policy,
        raw,
        RequestBodySensitivity::Public,
    ))
}

fn read(client: &impl BoundTransport) -> PreparedRequest<'_> {
    let endpoint = ok(client.endpoint_identity());
    prepared(endpoint, target(), policy(endpoint))
}

fn redirect() -> (TestServer, TcpListener) {
    let destination = ok(TcpListener::bind("127.0.0.1:0"));
    ok(destination.set_nonblocking(true));
    let location = format!("http://{}/redirect", ok(destination.local_addr()));
    let server = ok(test_server::spawn(
        "307 Temporary Redirect",
        &[("Location", &location)],
        b"redirect",
        Duration::ZERO,
    ));
    (server, destination)
}

fn assert_no_connection(listener: TcpListener) {
    assert!(
        matches!(listener.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
    );
}

fn assert_wire(server: &TestServer, expected: &str) -> test_server::RecordedRequest {
    let recorded = ok(server.request.recv_timeout(WAIT));
    let wire = ok(core::str::from_utf8(&recorded.bytes));
    assert!(wire.starts_with("GET /v1/items?page=1 HTTP/1.1\r\n"));
    let mut count = 0_usize;
    for (name, value) in wire.lines().filter_map(|line| line.split_once(':')) {
        assert!(!name.eq_ignore_ascii_case("authorization"));
        assert!(!name.eq_ignore_ascii_case("proxy-authorization"));
        if name.eq_ignore_ascii_case(NAME) {
            assert!(value.strip_prefix(' ') == Some(expected));
            count = count.saturating_add(1);
        }
    }
    assert_eq!(count, 1);
    assert_eq!(wire.matches(expected).count(), 1);
    recorded
}

#[test]
fn guarded_sources_are_wiped_on_both_paths_and_rejections_are_redacted() {
    let mut exact = [b'z'; MAX_NAMED_HEADER_TOKEN_BYTES];
    let token = ok(NamedHeaderToken::from_mut_bytes(&mut exact));
    assert!(exact.iter().all(|b| *b == 0));
    assert_eq!(format!("{token:?}"), "NamedHeaderToken([redacted])");
    let mut too_long = [b'z'; MAX_NAMED_HEADER_TOKEN_BYTES.saturating_add(1)];
    assert!(matches!(
        NamedHeaderToken::from_mut_bytes(&mut too_long),
        Err(NamedHeaderTokenError::TooLong)
    ));
    assert!(too_long.iter().all(|b| *b == 0));
    assert!(matches!(
        NamedHeaderToken::from_bytes(b""),
        Err(NamedHeaderTokenError::Empty)
    ));
    for byte in [0, b' ', b'\t', b'\n', b'\r', b',', 0x7f, 0x80, 0xff] {
        let mut source = *b"Fixture-A.1!";
        let Some(last) = source.last_mut() else {
            unreachable!("empty header fixture")
        };
        *last = byte;
        let result = NamedHeaderToken::from_secret_buffer(SecretBuffer::new(&mut source));
        assert!(source.iter().all(|b| *b == 0));
        assert!(matches!(result, Err(NamedHeaderTokenError::InvalidByte)));
        assert!(!format!("{result:?}").contains(ORIGINAL));
    }
    let mut guarded = *b"Fixture-B.2";
    assert!(NamedHeaderToken::from_secret_buffer(SecretBuffer::new(&mut guarded)).is_ok());
    assert!(guarded.iter().all(|b| *b == 0));
}

#[test]
fn credential_name_is_bounded_static_and_not_a_protocol_field() {
    let endpoint = https("https://control.example.test");
    for name in [
        "",
        "Authorization",
        "Proxy-Authorization",
        "Connection",
        "Host",
        "Content-Length",
        "User-Agent",
        "Cookie",
        "Content-Type",
        "X-Forwarded-Host",
        "X-HTTP-Method-Override",
        "X-Auth_Token",
        "X--Token",
        "X-Not A-Key",
        "X-Field\r\n-Key",
        "X-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-Token",
    ] {
        let drops = Arc::new(AtomicUsize::new(0));
        let scope = NamedHeaderCredentialScope::new(PROVIDER, SERVICE, endpoint.clone());
        let result = NamedHeaderCredential::new(name, observed(ORIGINAL, &drops), scope);
        assert!(matches!(
            result,
            Err(NamedHeaderCredentialError::InvalidName)
        ));
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }
    let scope = NamedHeaderCredentialScope::new(PROVIDER, SERVICE, endpoint);
    let api = ok(NamedHeaderCredential::new(
        "x-Api-KEY",
        token(ORIGINAL),
        scope,
    ));
    let attempt = NamedHeaderAttempt {
        name: api.header_name(),
        snapshot: ok(api.snapshot()),
        request: target(),
    };
    let injected = ok(attempt.inject());
    let request = ok(injected.request());
    let field = request
        .headers()
        .get("X-API-Key")
        .unwrap_or_else(|| unreachable!());
    assert_eq!(field.sensitivity(), HeaderSensitivity::Sensitive);
    assert!(field.value().as_str() == ORIGINAL);
    assert!(!format!("{api:?} {request:?} {field:?}").contains(ORIGINAL));
}

#[test]
fn retired_token_outlives_rotation_only_until_the_last_snapshot_drops() {
    let endpoint = https("https://control.example.test");
    let drops = Arc::new(AtomicUsize::new(0));
    let active = credential(&endpoint, observed(ORIGINAL, &drops));
    let before = ok(active.snapshot());
    let handle = active.clone();
    let generation = ok(handle.rotate_token(observed(REPLACEMENT, &drops)));
    assert_eq!(generation.get(), 2);
    assert_eq!(before.generation(), CredentialGeneration::INITIAL);
    assert_eq!(ok(active.snapshot()).generation(), generation);
    assert!(!format!("{before:?} {handle:?}").contains(ORIGINAL));
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    drop(before);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    drop(active);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    drop(handle);
    assert_eq!(drops.load(Ordering::SeqCst), 2);
}

#[cfg(panic = "unwind")]
#[test]
fn unavailable_state_fails_closed_and_wipes_rejected_rotation() {
    use std::boxed::Box;
    use std::panic::{catch_unwind, resume_unwind};

    let endpoint = https("https://control.example.test");
    let drops = Arc::new(AtomicUsize::new(0));
    let active = credential(&endpoint, observed(ORIGINAL, &drops));
    let previous = ok(active.snapshot());
    let unwind = catch_unwind(|| {
        let _guard = ok(active.0.current.write());
        resume_unwind(Box::new(()));
    });
    assert!(unwind.is_err());
    assert!(matches!(
        active.snapshot(),
        Err(CredentialStateError::Unavailable)
    ));
    let result = active.rotate_token(observed(REPLACEMENT, &drops));
    assert_eq!(result, Err(CredentialUpdateError::StateUnavailable));
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    drop(active);
    assert_eq!(previous.generation(), CredentialGeneration::INITIAL);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    drop(previous);
    assert_eq!(drops.load(Ordering::SeqCst), 2);
}
