use std::time::Duration;

use cloud_sdk::Method;
use cloud_sdk::transport::{
    ContentType, DeliveryPhase, RequestHeader, RequestHeaders, ResponseBuffer, TransportRequest,
};

use super::{RawAsyncTestExt, build_raw_loopback, policy};
use crate::asynchronous::{MAX_RAW_REQUEST_BODY_BYTES, RawHttpError};
use crate::test_server::spawn;

#[test]
fn buffered_empty_entities_have_unambiguous_wire_framing() {
    use crate::shared::transfer_tests::{check_empty_wire, empty_entity, ok};
    use cloud_sdk::transport::{
        BoundTransport, HeaderValue, drive_async_authorized_raw, drive_async_raw,
        drive_local_authorized_raw, drive_local_raw,
    };
    super::super::run_async_test(async {
        for method in [Method::Post, Method::Put, Method::Get] {
            for (local, authorized) in [(true, true), (false, true), (true, false), (false, false)]
            {
                let server = ok(spawn(
                    "200 OK",
                    &[("Content-Type", "application/json")],
                    b"{}",
                    Duration::ZERO,
                ));
                let client = ok(build_raw_loopback(&server.endpoint).ok_or(()));
                let policy = ok(policy(2).ok_or(()));
                let mut body = [0; 16];
                let mut response = ResponseBuffer::new(&mut body, 16, &mut []);
                let request = empty_entity(method);
                let expected = ok(client.endpoint_identity());
                let field = ok(HeaderValue::new("Bearer fixture"));
                let writer = response.writer();
                ok(match (local, authorized) {
                    (true, true) => {
                        drive_local_authorized_raw(
                            &client, expected, field, request, policy, writer,
                        )
                        .await
                    }
                    (false, true) => {
                        drive_async_authorized_raw(
                            &client, expected, field, request, policy, writer,
                        )
                        .await
                    }
                    (true, false) => drive_local_raw(&client, request, policy, writer).await,
                    (false, false) => drive_async_raw(&client, request, policy, writer).await,
                });
                check_empty_wire(&server, method, authorized);
            }
        }
    });
}

#[test]
fn public_path_accepts_exact_and_rejects_plus_one_request_body() {
    super::super::run_async_test(async {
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
        let Some(policy) = policy(2) else {
            unreachable!("security fixture construction failed")
        };
        let exact = std::vec![0x5a; MAX_RAW_REQUEST_BODY_BYTES];
        let mut body = [0xa5_u8; 16];
        let mut header_storage = [0xa5_u8; 128];
        let mut response = ResponseBuffer::new(&mut body, 16, &mut header_storage);
        assert!(
            client
                .execute_checked(
                    TransportRequest::new(Method::Post, target)
                        .with_headers(headers)
                        .with_body(&exact),
                    policy,
                    response.writer(),
                )
                .await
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
            client
                .execute_checked(
                    TransportRequest::new(Method::Post, target)
                        .with_headers(headers)
                        .with_body(&oversized),
                    policy,
                    response.writer(),
                )
                .await,
            Err(error)
                if error.phase() == DeliveryPhase::NotSent
                    && error.error() == &RawHttpError::RequestBodyTooLarge
        ));
    });
}
