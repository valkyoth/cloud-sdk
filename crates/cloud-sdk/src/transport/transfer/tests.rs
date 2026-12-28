use super::*;
use crate::transport::{RequestHeader, RequestTarget, StreamLimits};

fn ok<T, E: fmt::Debug>(value: Result<T, E>) -> T {
    value.unwrap_or_else(|e| unreachable!("unexpected fixture error: {e:?}"))
}

fn endpoint(scheme: EndpointScheme) -> EndpointIdentity<'static> {
    ok(EndpointIdentity::new(scheme, "object.example", 8443, "/v1"))
}

fn auth() -> TransferAuthorization<'static> {
    TransferAuthorization::Authorization(ok(HeaderValue::new("Scheme fixture")))
}

fn named(name: &'static str, value: &'static str) -> TransferAuthorization<'static> {
    TransferAuthorization::Named {
        name,
        value: ok(HeaderValue::new(value)),
    }
}

fn request<'a>(method: Method, fields: &'a [RequestHeader<'a>]) -> TransportRequest<'a> {
    TransportRequest::new(method, ok(RequestTarget::new("/file?part=1")))
        .with_headers(ok(RequestHeaders::new(fields)))
}

fn policy(kind: StreamKind, framing: StreamFraming, mode: StreamSinkMode) -> StreamPolicy {
    ok(StreamPolicy::new(
        kind,
        framing,
        mode,
        ok(StreamLimits::new(32, 4, 8, 24, 1)),
    ))
}

fn download<'a>(
    fields: &'a [RequestHeader<'a>],
    auth: TransferAuthorization<'a>,
) -> Result<PreparedTransfer<'a>, TransferError> {
    PreparedTransfer::new(
        endpoint(EndpointScheme::Https),
        request(Method::Get, fields),
        auth,
        policy(
            StreamKind::FiniteDownload,
            StreamFraming::ExecutorOwned,
            StreamSinkMode::Transactional,
        ),
    )
}

#[test]
fn presigned_targets_cannot_be_replaced_by_form_queries_or_other_credentials() {
    use crate::transport::{FormQuery, RequestPath};
    let mode = TransferAuthorization::PresignedQuery;
    let mut buffer = [0; 64];
    let form = ok(RequestTarget::assemble(
        ok(RequestPath::new("/file")),
        RequestQuery::Form(ok(FormQuery::new("q=one+two"))),
        &mut buffer,
    ));
    for bad in [
        ok(RequestTarget::new("/file")),
        ok(RequestTarget::new("/file?")),
        form,
    ] {
        let result = PreparedTransfer::new(
            endpoint(EndpointScheme::Https),
            TransportRequest::new(Method::Get, bad),
            mode,
            policy(
                StreamKind::FiniteDownload,
                StreamFraming::ExecutorOwned,
                StreamSinkMode::Transactional,
            ),
        );
        assert_eq!(result.err(), Some(TransferError::InvalidCredential));
    }
    let prepared = ok(download(&[], mode));
    assert!(matches!(
        prepared.authorization(),
        TransferAuthorization::PresignedQuery
    ));
    assert_eq!(prepared.request().target().as_str(), "/file?part=1");
    for name in [
        "x-auth-token",
        "X-API-Key",
        "X-Amz-Security-Token",
        "cookie",
    ] {
        let fields = [ok(RequestHeader::sensitive(name, "fixture"))];
        assert_eq!(
            download(&fields, mode).err(),
            Some(TransferError::InvalidHeaders)
        );
    }
}

#[test]
fn prepared_metadata_is_preserved_and_http_is_never_an_origin() {
    let fields = [
        ok(RequestHeader::new(
            "content-type",
            "application/octet-stream",
        )),
        ok(RequestHeader::sensitive("X-Session-Token", "fixture")),
    ];
    let request = request(Method::Put, &fields);
    let policy = policy(
        StreamKind::FiniteUpload,
        StreamFraming::Declared(1),
        StreamSinkMode::Direct,
    );
    let expected = endpoint(EndpointScheme::Https);
    let transfer = ok(PreparedTransfer::new(expected, request, auth(), policy));
    assert_eq!(transfer.expected(), expected);
    assert_eq!(transfer.request().method(), Method::Put);
    assert_eq!(transfer.policy(), policy);
    let TransferAuthorization::Authorization(value) = transfer.authorization() else {
        unreachable!()
    };
    assert_eq!(value.as_str(), "Scheme fixture");
    assert_eq!(
        PreparedTransfer::new(endpoint(EndpointScheme::Http), request, auth(), policy).err(),
        Some(TransferError::HttpsRequired)
    );
}

#[test]
fn finite_framing_body_and_visibility_cannot_be_substituted() {
    use StreamFraming::{Declared, ExecutorOwned};
    use StreamKind::{CallerCancelledEvent, FiniteDownload, FiniteUpload};
    use StreamSinkMode::{Direct, Transactional};

    let fields = [ok(RequestHeader::new(
        "content-type",
        "application/octet-stream",
    ))];
    let put = request(Method::Put, &fields);
    let get = request(Method::Get, &[]);
    let upload = policy(FiniteUpload, Declared(1), Direct);
    let download = policy(FiniteDownload, Declared(1), Transactional);
    for (req, stream) in [
        (put.with_body(b"a"), upload),
        (get.with_body(b"a"), download),
        (put, download),
        (request(Method::Get, &fields), upload),
        (request(Method::Head, &fields), upload),
        (request(Method::Put, &[]), upload),
        (put, policy(FiniteUpload, Declared(0), Direct)),
        (put, policy(FiniteUpload, ExecutorOwned, Direct)),
        (put, policy(FiniteUpload, Declared(1), Transactional)),
        (get, policy(FiniteDownload, Declared(1), Direct)),
        (
            get,
            policy(CallerCancelledEvent, ExecutorOwned, Transactional),
        ),
    ] {
        assert_eq!(
            PreparedTransfer::new(endpoint(EndpointScheme::Https), req, auth(), stream).err(),
            Some(TransferError::InvalidPolicy)
        );
    }
}

#[test]
fn credentials_are_explicit_and_unambiguous() {
    for name in [
        "Host",
        "Authorization",
        "X-Auth_Token",
        "X--Key",
        "X-Api-Keys",
        "X-!-Key",
    ] {
        assert_eq!(
            download(&[], named(name, "fixture")).err(),
            Some(TransferError::InvalidCredential)
        );
    }
    for auth in [
        named("X-Auth-Token", ""),
        named("X-Auth-Token", "a,b"),
        named("X-Auth-Token", "Bearer fixture"),
        TransferAuthorization::Authorization(ok(HeaderValue::new(""))),
    ] {
        assert_eq!(
            download(&[], auth).err(),
            Some(TransferError::InvalidCredential)
        );
    }
    let credential = named("X-Auth-Token", "fixture");
    assert!(download(&[], credential).is_ok());
    for alias in ["x-Auth-TOKEN", "x_auth_token", "X-Api-Key"] {
        let fields = [ok(RequestHeader::sensitive(alias, "other"))];
        assert_eq!(
            download(&fields, credential).err(),
            Some(TransferError::InvalidHeaders)
        );
    }
    let name = ok(HeaderName::new("X-Auth-Token"));
    let other = ok(HeaderName::new("x_auth_TOKEN"));
    assert_ne!(name, other);
    assert!(name.aliases(other));
    assert!(!other.is_credential_extension());
}

#[test]
fn header_ownership_coding_and_full_object_semantics_are_checked_before_io() {
    for name in ["Range", "If-Range"] {
        let fields = [ok(RequestHeader::new(name, "bytes=0-1"))];
        assert_eq!(
            download(&fields, auth()).err(),
            Some(TransferError::InvalidPolicy)
        );
    }
    for name in [
        "Cookie",
        "X-Session-Token",
        "X-HTTP-Method-Override",
        "Expect",
        "Accept-Encoding",
        "Content_Length",
    ] {
        let fields = [ok(RequestHeader::new(name, "other"))];
        assert_eq!(
            download(&fields, auth()).err(),
            Some(TransferError::InvalidHeaders)
        );
    }
    let fields = [ok(RequestHeader::new("Accept-Encoding", "identity"))];
    assert!(download(&fields, auth()).is_ok());
}

#[test]
fn automatic_identity_and_authorization_also_consume_the_bounded_header_budget() {
    let value = ok(core::str::from_utf8(&[b'a'; 1024]));
    let fields =
        ["a", "b", "c", "d", "e", "f", "g"].map(|field| ok(RequestHeader::new(field, value)));
    assert!(download(&fields, auth()).is_ok());
    let credential = TransferAuthorization::Authorization(ok(HeaderValue::new(value)));
    assert_eq!(
        download(&fields, credential).err(),
        Some(TransferError::InvalidHeaders)
    );
    let many = [
        "aa", "ab", "ac", "ad", "ae", "af", "ag", "ah", "ai", "aj", "ba", "bb", "bc", "bd", "be",
        "bf", "bg", "bh", "bi", "bj", "ca", "cb", "cc", "cd", "ce", "cf", "cg", "ch", "ci", "cj",
        "ck",
    ]
    .map(|field| ok(RequestHeader::new(field, "x")));
    assert_eq!(
        download(&many, auth()).err(),
        Some(TransferError::InvalidHeaders)
    );
}
