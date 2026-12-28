use super::build_raw_loopback;
use crate::{
    shared::event_tests::*,
    test_server::{spawn, spawn_raw_response},
};
use cloud_sdk::{Method, transport::*};
use std::{format, net::TcpListener, time::Duration, vec::Vec};

#[test]
fn events_post_returns_checked_head_and_single_use_live_source() {
    let server = ok(spawn("200 OK", HEAD, DATA, Duration::ZERO));
    let client = build_raw_loopback(&server.endpoint).unwrap_or_else(|| unreachable!());
    let mut fields = [0; 256];
    let mut head = ResponseBuffer::new(&mut [], 0, &mut fields);
    let exchange = client.events();
    let expected = ok(client.endpoint_identity());
    ok(exchange.execute_authorized(
        expected,
        credential(),
        post(&headers()),
        policy(),
        head.writer(),
    ));
    verify(&head, &server);
    assert!(!format!("{exchange:?}").contains("fixture"));
    assert!(
        exchange
            .execute_authorized(
                expected,
                credential(),
                post(&headers()),
                policy(),
                head.writer()
            )
            .is_err()
    );
    let Some(mut source) = exchange.into_source() else {
        unreachable!()
    };
    assert_eq!(source.replayability(), StreamReplayability::NotReplayable);
    let mut buffer = [0; 3];
    let mut data = Vec::new();
    loop {
        match ok(source.read_chunk(&mut buffer)) {
            StreamRead::Chunk(n) => {
                data.extend_from_slice(buffer.get(..n).unwrap_or_else(|| unreachable!()))
            }
            StreamRead::Wait => continue,
            StreamRead::End => break,
        }
    }
    assert_eq!(data, DATA);
}

#[test]
fn events_denies_anonymous_other_origin_ambient_headers_and_non_post_before_io() {
    let listener = ok(TcpListener::bind("127.0.0.1:0"));
    ok(listener.set_nonblocking(true));
    let address = ok(listener.local_addr());
    let client =
        build_raw_loopback(&format!("http://{address}/v1")).unwrap_or_else(|| unreachable!());
    let expected = ok(client.endpoint_identity());
    let foreign = ok(EndpointIdentity::new(
        EndpointScheme::Http,
        "127.0.0.1",
        address.port(),
        "/other",
    ));
    let mut fields = [0; 128];
    let mut head = ResponseBuffer::new(&mut [], 0, &mut fields);
    let headers = headers();
    let [a, b] = headers;
    let extras = [a, b, ok(RequestHeader::new("x-other", "other"))];
    let target = ok(RequestTarget::new("/events"));
    for (origin, request) in [
        (foreign, post(&headers)),
        (expected, post(&extras)),
        (expected, TransportRequest::new(Method::Get, target)),
    ] {
        let exchange = client.events();
        let Err(failure) =
            exchange.execute_authorized(origin, credential(), request, policy(), head.writer())
        else {
            unreachable!()
        };
        assert_eq!(failure.phase(), DeliveryPhase::NotSent);
        assert!(exchange.into_source().is_none());
    }
    assert!(
        client
            .events()
            .execute(post(&headers), policy(), head.writer())
            .is_err()
    );
    assert!(!head.writer().is_committed());
    assert!(
        listener
            .accept()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock)
    );
}

#[test]
fn events_rejects_bad_media_framing_and_partial_or_oversized_success() {
    for raw in [
        "200 OK\r\nContent-Type: application/json\r\nContent-Length: 1",
        "200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 65",
        "200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 0",
        "200 OK\r\nContent-Type: text/event-stream\r\nContent-Encoding: gzip\r\nContent-Length: 4",
        "200 OK\r\nContent-Type: text/event-stream\r\nContent-Range: bytes 0-3/5\r\nContent-Length: 4",
        "200 OK\r\nContent-Type: text/event-stream\r\nTrailer: x-quota\r\nTransfer-Encoding: chunked",
        "200 OK\r\nContent-Type: text/event-stream\r\nConnection: close",
        "206 Partial Content\r\nContent-Type: text/event-stream\r\nContent-Length: 4",
    ] {
        let server = ok(spawn_raw_response(
            format!("HTTP/1.1 {raw}\r\n\r\ntest").as_bytes(),
        ));
        let client = build_raw_loopback(&server.endpoint).unwrap_or_else(|| unreachable!());
        let mut fields = [0; 256];
        let mut head = ResponseBuffer::new(&mut [], 0, &mut fields);
        let exchange = client.events();
        let Err(failure) = exchange.execute_authorized(
            ok(client.endpoint_identity()),
            credential(),
            post(&headers()),
            policy(),
            head.writer(),
        ) else {
            unreachable!()
        };
        assert_eq!(failure.phase(), DeliveryPhase::ResponseStarted);
        assert!(!head.writer().is_committed());
        assert!(exchange.into_source().is_none());
    }
}
