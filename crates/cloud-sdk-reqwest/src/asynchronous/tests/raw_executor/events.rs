use super::{build_raw_loopback, run_async_test};
use crate::{
    shared::event_tests::*,
    test_server::{spawn, spawn_raw_response, spawn_raw_split},
};
use cloud_sdk::transport::*;
use std::time::Duration;

#[test]
fn events_post_parity_and_error_heads_never_publish_or_redirect() {
    run_async_test(async {
        for local in [false, true] {
            for (status, code) in [
                ("200 OK", 200),
                ("302 Found", 302),
                ("401 Unauthorized", 401),
                ("429 Too Many Requests", 429),
            ] {
                let (fields, body) = if code == 200 {
                    (HEAD, DATA)
                } else {
                    (
                        [
                            ("Content-Type", "application/json"),
                            ("X-Quota", "2"),
                            ("Location", "/other"),
                        ]
                        .as_slice(),
                        b"{}".as_slice(),
                    )
                };
                let server = ok(spawn(status, fields, body, Duration::ZERO));
                let client = build_raw_loopback(&server.endpoint).unwrap_or_else(|| unreachable!());
                let exchange = client.events();
                let mut retained = [0; 256];
                let mut bytes = [0; 16];
                let mut head = ResponseBuffer::new(&mut bytes, 16, &mut retained);
                let origin = ok(exchange.endpoint_identity());
                if local {
                    ok(drive_local_authorized_raw(
                        &exchange,
                        origin,
                        credential(),
                        post(&headers()),
                        policy(),
                        head.writer(),
                    )
                    .await);
                } else {
                    ok(drive_async_authorized_raw(
                        &exchange,
                        origin,
                        credential(),
                        post(&headers()),
                        policy(),
                        head.writer(),
                    )
                    .await);
                }
                if code != 200 {
                    assert!(exchange.into_source().is_none());
                    ok(head.with_response(|h| {
                        assert_eq!(h.status().get(), code);
                        assert_eq!(h.body(), b"{}");
                        assert!(h.headers().get("x-quota").is_some());
                    }));
                    continue;
                }
                verify(&head, &server);
                let Some(mut source) = exchange.into_source() else {
                    unreachable!()
                };
                let mut out = [0; 64];
                let mut data = std::vec::Vec::new();
                loop {
                    let n = if local {
                        ok(source.read_chunk_local(&mut out).await)
                    } else {
                        ok(source.read_chunk(&mut out).await)
                    };
                    match n {
                        StreamRead::Chunk(n) => {
                            data.extend_from_slice(out.get(..n).unwrap_or_else(|| unreachable!()))
                        }
                        StreamRead::Wait => continue,
                        StreamRead::End => break,
                    }
                }
                assert_eq!(data, DATA);
            }
        }
    });
}

#[test]
fn events_interrupted_read_closes_source_without_preloading() {
    run_async_test(async {
        let first=b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n1\r\na\r\n";
        let server = ok(spawn_raw_split(
            first,
            b"1\r\nb\r\n0\r\n\r\n",
            Duration::from_secs(2),
        ));
        let client = build_raw_loopback(&server.endpoint).unwrap_or_else(|| unreachable!());
        let exchange = client.events();
        let mut retained = [0; 256];
        let mut head = ResponseBuffer::new(&mut [], 0, &mut retained);
        ok(drive_async_authorized_raw(
            &exchange,
            ok(exchange.endpoint_identity()),
            credential(),
            post(&headers()),
            policy(),
            head.writer(),
        )
        .await);
        let Some(mut source) = exchange.into_source() else {
            unreachable!()
        };
        let mut out = [0; 16];
        assert_eq!(ok(source.read_chunk(&mut out).await), StreamRead::Chunk(1));
        assert!(
            tokio::time::timeout(Duration::from_millis(10), source.read_chunk(&mut out))
                .await
                .is_err()
        );
        assert!(source.read_chunk(&mut out).await.is_err());
    });
}

#[test]
fn events_chunked_overflow_and_truncated_bodies_do_not_report_eof() {
    run_async_test(async {
        for wire in [
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 8\r\n\r\nhalf".as_slice(),
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n41\r\n01234567890123456789012345678901234567890123456789012345678901234\r\n0\r\n\r\n"
        ]{
            let server=ok(spawn_raw_response(wire));
            let client=build_raw_loopback(&server.endpoint).unwrap_or_else(||unreachable!());
            let exchange=client.events();
            let mut retained=[0;256];
            let mut head=ResponseBuffer::new(&mut [],0,&mut retained);
            ok(drive_async_authorized_raw(&exchange,ok(exchange.endpoint_identity()),credential(),post(&headers()),policy(),head.writer()).await);
            let Some(mut source)=exchange.into_source()else{unreachable!()};
            let mut out=[0;16];
            while let Ok(progress)=source.read_chunk(&mut out).await{assert_ne!(progress,StreamRead::End);}
            assert!(source.read_chunk(&mut out).await.is_err());
        }
    });
}
