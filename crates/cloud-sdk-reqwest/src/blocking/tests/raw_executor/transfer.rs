use super::{build_raw_loopback, json_policy};
use crate::blocking::{RawBlockingClient, RawHttpError};
use crate::shared::transfer_tests::*;
use crate::test_server::{spawn, spawn_raw_response};
use cloud_sdk::{Method, transport::*};
use std::{format, net::TcpListener, time::Duration};

fn client(endpoint: &str) -> RawBlockingClient {
    build_raw_loopback(endpoint).unwrap_or_else(|| unreachable!())
}

fn response_policy() -> RawResponsePolicy<'static> {
    json_policy(&[]).unwrap_or_else(|| unreachable!())
}

#[test]
fn ranged_patch_preserves_declared_length_and_endpoints() {
    let server = ok(spawn(
        "202 Accepted",
        &[("Content-Type", "application/json")],
        b"{}",
        Duration::ZERO,
    ));
    let client = client(&server.endpoint);
    let fields = ranged_fields();
    let prepared = transfer(
        origin(&client),
        &fields,
        "Bearer fixture",
        Method::Patch,
        StreamFraming::Declared(6),
    );
    let mut body = [0; 16];
    let mut response = ResponseBuffer::new(&mut body, 16, &mut []);
    ok(client.upload_prepared(
        prepared,
        response_policy(),
        &mut Source::new(),
        &mut [0; 4],
        response.writer(),
    ));
    verify_wire(&server, Method::Patch, "Bearer fixture");
}

#[test]
fn prepared_upload_and_transactional_download_send_one_exact_field() {
    for auth in AUTH {
        let fields = fields(auth);
        let server = ok(spawn(
            "200 OK",
            &[("Content-Type", "application/json")],
            b"{}",
            Duration::ZERO,
        ));
        let upload = client(&server.endpoint);
        let mut source = Source::new();
        let mut scratch = [0xa5; 4];
        let mut body = [0xa5; 16];
        let mut headers = [0xa5; 64];
        let mut response = ResponseBuffer::new(&mut body, 16, &mut headers);
        let prepared = transfer(
            origin(&upload),
            &fields,
            auth,
            Method::Put,
            StreamFraming::Declared(6),
        );
        ok(upload.upload_prepared(
            prepared,
            response_policy(),
            &mut source,
            &mut scratch,
            response.writer(),
        ));
        assert_eq!(source.reads, 4);
        assert_eq!(scratch, [0; 4]);
        ok(response.with_response(|value| assert_eq!(value.body(), b"{}")));
        verify_wire(&server, Method::Put, auth);

        let server = ok(spawn("200 OK", &[], b"abcdef", Duration::ZERO));
        let download = client(&server.endpoint);
        let prepared = transfer(
            origin(&download),
            &fields,
            auth,
            Method::Get,
            StreamFraming::Declared(6),
        );
        let mut sink = Sink::default();
        let mut outcome = StreamOutcome::new();
        scratch.fill(0xa5);
        ok(download.download_prepared(prepared, &mut sink, &mut scratch, &mut outcome));
        sink.verify(outcome, &scratch);
        verify_wire(&server, Method::Get, auth);
    }
}

#[test]
fn origin_or_direction_mismatch_is_not_sent_and_never_reads_the_source() {
    let listener = ok(TcpListener::bind("127.0.0.1:0"));
    ok(listener.set_nonblocking(true));
    let address = ok(listener.local_addr());
    let client = client(&format!("http://{address}/v1"));
    let fields = fields("named-fixture");
    let port = address.port();
    for (host, port, path) in [
        ("127.0.0.2", port, "/v1"),
        ("127.0.0.1", if port == 1 { 2 } else { 1 }, "/v1"),
        ("127.0.0.1", port, "/v10"),
    ] {
        let expected = ok(EndpointIdentity::new(
            EndpointScheme::Https,
            host,
            port,
            path,
        ));
        let prepared = |method| {
            transfer(
                expected,
                &fields,
                "named-fixture",
                method,
                StreamFraming::Declared(6),
            )
        };
        let mut source = Source::new();
        let mut scratch = [0xa5; 4];
        let mut response = ResponseBuffer::new(&mut [], 0, &mut []);
        let error = client.upload_prepared(
            prepared(Method::Put),
            response_policy(),
            &mut source,
            &mut scratch,
            response.writer(),
        );
        assert_eq!(
            error,
            Err(TransportFailure::not_sent(RawHttpError::TargetRejected))
        );
        assert_eq!(source.reads, 0);
        assert!(!response.writer().is_committed());
        assert_eq!(scratch, [0; 4]);
        let mut outcome = StreamOutcome::new();
        let mut sink = Sink::default();
        scratch.fill(0xa5);
        let error =
            client.download_prepared(prepared(Method::Get), &mut sink, &mut scratch, &mut outcome);
        assert_eq!(
            error.err(),
            Some(TransportFailure::not_sent(StreamExecutionError::Source(
                RawHttpError::TargetRejected
            )))
        );
        assert_eq!(outcome.state(), StreamState::NotStarted);
        sink.rolled_back(StreamPartialState::Clean, &scratch);
    }
    let wrong = transfer(
        origin(&client),
        &fields,
        "named-fixture",
        Method::Put,
        StreamFraming::Declared(6),
    );
    let mut sink = Sink::default();
    let mut scratch = [0xa5; 2];
    let mut outcome = StreamOutcome::new();
    assert_eq!(
        client
            .download_prepared(wrong, &mut sink, &mut scratch, &mut outcome)
            .err(),
        Some(TransportFailure::not_sent(StreamExecutionError::Source(
            RawHttpError::RequestBuildFailed
        )))
    );
    sink.rolled_back(StreamPartialState::Clean, &scratch);
    let mut sink = Sink::default();
    assert_eq!(
        client
            .download_prepared(get(&client), &mut sink, &mut [], &mut outcome)
            .err(),
        Some(TransportFailure::not_sent(
            StreamExecutionError::EmptyScratch
        ))
    );
    sink.rolled_back(StreamPartialState::Clean, &[]);
    assert!(
        listener
            .accept()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock)
    );
}

#[test]
fn transactional_writes_and_commit_fail_without_publishing() {
    for fault in ["zero", "overflow", "write", "commit"] {
        let server = ok(spawn("200 OK", &[], b"abcdef", Duration::ZERO));
        let client = client(&server.endpoint);
        let mut sink = Sink {
            fault: Some(fault),
            ..Sink::default()
        };
        let mut scratch = [0xa5; 2];
        let mut outcome = StreamOutcome::new();
        let failure = client
            .download_prepared(get(&client), &mut sink, &mut scratch, &mut outcome)
            .err()
            .unwrap_or_else(|| unreachable!());
        assert_eq!(failure.observed_status(), Some(StatusCode::OK));
        match fault {
            "zero" | "overflow" => {
                assert!(matches!(failure.error(), StreamExecutionError::Progress(_)))
            }
            _ => assert!(matches!(failure.error(), StreamExecutionError::Sink(_))),
        }
        assert!(!format!("{failure:?} {failure}").contains("fixture"));
        assert_eq!(outcome.state(), StreamState::Failed);
        assert_eq!(sink.commits, usize::from(fault == "commit"));
        sink.rolled_back(StreamPartialState::RollbackRequired, &scratch);
    }
}

#[test]
fn prepared_upload_rejects_nonidentity_redirect_and_large_response_before_commit() {
    for (response, expected) in [
        ("302 Found\r\nLocation: /other", RawHttpError::InvalidStatus),
        (
            "200 OK\r\nContent-Encoding: gzip",
            RawHttpError::InvalidResponseHeader,
        ),
        ("200 OK", RawHttpError::ResponseTooLarge),
    ] {
        let wire = format!(
            "HTTP/1.1 {response}\r\nContent-Type: application/json\r\nContent-Length: 17\r\n\r\n"
        );
        let server = ok(spawn_raw_response(wire.as_bytes()));
        let client = client(&server.endpoint);
        let mut scratch = [0xa5; 4];
        let mut body = [0xa5; 16];
        let mut headers = [0xa5; 64];
        let mut output = ResponseBuffer::new(&mut body, 16, &mut headers);
        let fields = fields("named-fixture");
        let prepared = transfer(
            origin(&client),
            &fields,
            "named-fixture",
            Method::Put,
            StreamFraming::Declared(6),
        );
        let error = client
            .upload_prepared(
                prepared,
                response_policy(),
                &mut Source::new(),
                &mut scratch,
                output.writer(),
            )
            .err()
            .unwrap_or_else(|| unreachable!());
        assert_eq!(error.error(), &expected);
        assert_eq!(error.phase(), DeliveryPhase::ResponseStarted);
        assert!(error.observed_status().is_some());
        assert!(!output.writer().is_committed());
        drop(output);
        assert_eq!(scratch, [0; 4]);
        assert_eq!(body, [0; 16]);
        assert_eq!(headers, [0; 64]);
    }
}
