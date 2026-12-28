use std::time::Duration;

use cloud_sdk::Method;
use cloud_sdk::transport::{
    BlockingRawHttpExecutor, ContentType, DeliveryPhase, RequestHeader, RequestHeaders,
    ResponseBuffer, TransportRequest,
};

use super::{build_raw_loopback, json_policy};
use crate::blocking::{MAX_RAW_REQUEST_BODY_BYTES, RawHttpError};
use crate::test_server::spawn;

#[test]
fn buffered_empty_entities_have_unambiguous_wire_framing() {
    use crate::shared::transfer_tests::{check_empty_wire, empty_entity, ok};
    use cloud_sdk::transport::{BlockingAuthorizedRawHttpExecutor, BoundTransport, HeaderValue};
    for method in [Method::Post, Method::Put, Method::Get] {
        for authorized in [false, true] {
            let server = ok(spawn(
                "200 OK",
                &[("Content-Type", "application/json")],
                b"{}",
                Duration::ZERO,
            ));
            let client = ok(build_raw_loopback(&server.endpoint).ok_or(()));
            let policy = ok(json_policy(&[]).ok_or(()));
            let mut body = [0; 16];
            let mut response = ResponseBuffer::new(&mut body, 16, &mut []);
            let request = empty_entity(method);
            if authorized {
                ok(client.execute_authorized(
                    ok(client.endpoint_identity()),
                    ok(HeaderValue::new("Bearer fixture")),
                    request,
                    policy,
                    response.writer(),
                ));
            } else {
                ok(client.execute(request, policy, response.writer()));
            }
            check_empty_wire(&server, method, authorized);
        }
    }
}

#[test]
fn public_path_accepts_exact_and_rejects_plus_one_request_body() {
    let Ok(server) = spawn(
        "200 OK",
        &[("Content-Type", "application/json")],
        b"{}",
        Duration::ZERO,
    ) else {
        unreachable!("security fixture construction failed");
    };
    let Some(client) = build_raw_loopback(&server.endpoint) else {
        unreachable!("security fixture construction failed");
    };
    let Ok(target) = cloud_sdk::transport::RequestTarget::new("/servers") else {
        unreachable!("security fixture construction failed");
    };
    let header_values = [RequestHeader::content_type(ContentType::JSON)];
    let Ok(headers) = RequestHeaders::new(&header_values) else {
        unreachable!("security fixture construction failed");
    };
    let Some(policy) = json_policy(&[]) else {
        unreachable!("security fixture construction failed");
    };
    let exact = std::vec![0x5a; MAX_RAW_REQUEST_BODY_BYTES];
    let mut body = [0xa5_u8; 16];
    let mut header_storage = [0xa5_u8; 128];
    let mut response = ResponseBuffer::new(&mut body, 16, &mut header_storage);
    assert!(
        client
            .execute(
                TransportRequest::new(Method::Post, target)
                    .with_headers(headers)
                    .with_body(&exact),
                policy,
                response.writer(),
            )
            .is_ok()
    );
    drop(exact);

    let Some(client) = build_raw_loopback("http://127.0.0.1:9/v1") else {
        unreachable!("security fixture construction failed");
    };
    let oversized = std::vec![0x5a; MAX_RAW_REQUEST_BODY_BYTES.saturating_add(1)];
    let mut body = [0xa5_u8; 16];
    let mut header_storage = [0xa5_u8; 128];
    let mut response = ResponseBuffer::new(&mut body, 16, &mut header_storage);
    assert!(matches!(
        client.execute(
            TransportRequest::new(Method::Post, target)
                .with_headers(headers)
                .with_body(&oversized),
            policy,
            response.writer(),
        ),
        Err(error)
            if error.phase() == DeliveryPhase::NotSent
                && error.error() == &RawHttpError::RequestBodyTooLarge
    ));
}
