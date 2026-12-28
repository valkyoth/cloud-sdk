pub(crate) use super::transfer_tests::ok;
use crate::test_server::TestServer;
use cloud_sdk::{Method, transport::*};
use std::time::Duration;

pub(crate) const DATA: &[u8] = b"data: sample\n\ndata: [DONE]\n\n";
pub(crate) const HEAD: &[(&str, &str)] = &[
    ("Content-Type", "text/event-stream; charset=utf-8"),
    ("X-Quota", "2"),
];

pub(crate) fn headers() -> [RequestHeader<'static>; 2] {
    [
        RequestHeader::accept(MediaType::EVENT_STREAM),
        RequestHeader::content_type(ContentType::JSON),
    ]
}

pub(crate) fn post<'a>(headers: &'a [RequestHeader<'a>]) -> TransportRequest<'a> {
    TransportRequest::new(Method::Post, ok(RequestTarget::new("/events")))
        .with_headers(ok(RequestHeaders::new(headers)))
        .with_body(b"{}")
}
pub(crate) fn credential() -> HeaderValue<'static> {
    ok(HeaderValue::new("Bearer fixture"))
}
pub(crate) fn policy() -> RawResponsePolicy<'static> {
    ok(RawResponsePolicy::new(
        64,
        16,
        ResponseMediaPolicy::Required(&[MediaType::EVENT_STREAM]),
        ResponseMediaPolicy::Optional(&[MediaType::JSON]),
        &[
            ok(HeaderName::new("content-type")),
            ok(HeaderName::new("x-quota")),
        ],
        0,
    ))
}
pub(crate) fn verify(head: &ResponseBuffer<'_>, server: &TestServer) {
    ok(head.with_response(|value| {
        assert_eq!(value.status(), StatusCode::OK);
        assert!(value.body().is_empty());
        assert_eq!(
            value.headers().get("x-quota").map(|h| h.value()),
            Some(b"2".as_slice())
        );
    }));
    let bytes = ok(server.request.recv_timeout(Duration::from_secs(2))).bytes;
    let wire = ok(core::str::from_utf8(&bytes));
    assert!(wire.starts_with("POST /v1/events HTTP/1.1\r\n"));
    assert_eq!(wire.matches("authorization:").count(), 1);
    assert!(wire.contains("authorization: Bearer fixture\r\n"));
    assert!(wire.contains("accept-encoding: identity\r\n"));
    assert!(wire.ends_with("\r\n\r\n{}"));
}
