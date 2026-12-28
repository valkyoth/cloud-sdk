use super::*;
use std::{format, net::TcpListener};

#[test]
fn losing_the_connection_after_request_delivery_does_not_replay() {
    use std::{io::Read, thread, vec::Vec};

    run_async_test(async {
        for method in [Method::Get, Method::Put] {
            let listener = ok(TcpListener::bind("127.0.0.1:0"));
            let client = client(&format!("http://{}/v1", ok(listener.local_addr())));
            let first = ok(listener.try_clone());
            let worker = thread::spawn(move || {
                let (mut stream, _) = ok(first.accept());
                ok(stream.set_read_timeout(Some(Duration::from_secs(2))));
                let mut wire = Vec::new();
                let end = if method == Method::Get {
                    b"\r\n\r\n".as_slice()
                } else {
                    b"\r\n\r\nabcdef"
                };
                while !wire.ends_with(end) {
                    let mut byte = [0];
                    ok(stream.read_exact(&mut byte));
                    wire.extend_from_slice(&byte);
                    assert!(wire.len() <= 4096);
                }
                // Close without a response. Keep the original listener open
                // to make any second connection visible in its accept queue.
            });
            let mut scratch = [0xa5; 2];
            let fields = fields("named-fixture");
            let prepared = transfer(
                origin(&client),
                &fields,
                "named-fixture",
                method,
                StreamFraming::Declared(6),
            );
            if method == Method::Get {
                let mut sink = Sink::default();
                let mut outcome = StreamOutcome::new();
                let failure = client
                    .download_prepared(prepared, &mut sink, &mut scratch, &mut outcome)
                    .await;
                assert_eq!(
                    failure.err(),
                    Some(TransportFailure::possibly_sent(
                        StreamExecutionError::Source(RawHttpError::RequestFailed)
                    ))
                );
                sink.rolled_back(StreamPartialState::Clean, &scratch);
            } else {
                let mut response = ResponseBuffer::new(&mut [], 0, &mut []);
                let mut source = Source::new();
                let failure = client
                    .upload_prepared(
                        prepared,
                        response_policy(),
                        &mut source,
                        &mut scratch,
                        response.writer(),
                    )
                    .await;
                assert_eq!(
                    failure,
                    Err(TransportFailure::possibly_sent(RawHttpError::RequestFailed))
                );
                assert!(!response.writer().is_committed());
                assert_eq!(source.reads, 4);
                assert_eq!(scratch, [0; 2]);
            }
            ok(worker.join());
            ok(listener.set_nonblocking(true));
            assert!(
                listener
                    .accept()
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock)
            );
        }
    });
}

#[test]
fn rejected_uploads_cannot_reach_the_wire_before_first_exchange_poll() {
    // Unlike the yielding success fixture this source reports all of its
    // framing information before the exchange can be polled.
    struct Immediate(Source);
    impl LocalAsyncStreamSource for Immediate {
        type Error = ();
        fn replayability(&self) -> StreamReplayability<'_> {
            StreamReplayability::NotReplayable
        }
        async fn read_chunk_local<'a>(
            &'a mut self,
            output: &'a mut [u8],
        ) -> Result<StreamRead, ()> {
            BlockingStreamSource::read_chunk(&mut self.0, output)
        }
    }

    run_async_test(async {
        let listener = ok(TcpListener::bind("127.0.0.1:0"));
        ok(listener.set_nonblocking(true));
        let client = client(&format!("http://{}/v1", ok(listener.local_addr())));
        let fields = fields("named-fixture");
        for bytes in [b"".as_slice(), b"a", b"abc"] {
            let prepared = transfer(
                origin(&client),
                &fields,
                "named-fixture",
                Method::Put,
                StreamFraming::Declared(2),
            );
            let mut source = Immediate(Source { bytes, reads: 0 });
            let mut scratch = [0xa5; 2];
            let mut response = ResponseBuffer::new(&mut [], 0, &mut []);
            let error = client
                .upload_prepared_local(
                    prepared,
                    response_policy(),
                    &mut source,
                    &mut scratch,
                    response.writer(),
                )
                .await;
            assert_eq!(
                error,
                Err(TransportFailure::not_sent(RawHttpError::RequestFailed))
            );
            assert_eq!(scratch, [0; 2]);
            assert!(!response.writer().is_committed());
        }
        assert!(
            listener
                .accept()
                .is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock)
        );
    });
}

#[test]
fn rejected_response_heads_never_reach_the_sink() {
    run_async_test(async {
        let other = ok(TcpListener::bind("127.0.0.1:0"));
        ok(other.set_nonblocking(true));
        let redirect = format!(
            "307 Temporary Redirect\r\nLocation: http://{}/substitute",
            ok(other.local_addr())
        );
        for (head, expected_status, cause) in [
            (redirect.as_str(), 307, RawHttpError::InvalidStatus),
            (
                "401 Unauthorized\r\nWWW-Authenticate: Bearer realm=\"fixture\"",
                401,
                RawHttpError::InvalidStatus,
            ),
            (
                "206 Partial Content\r\nContent-Length: 6",
                206,
                RawHttpError::InvalidStatus,
            ),
            (
                "200 OK\r\nContent-Length: 6\r\nContent-Range: bytes 0-5/7",
                200,
                RawHttpError::InvalidResponseHeader,
            ),
            (
                "200 OK\r\nContent-Length: 6\r\nContent-Encoding: gzip",
                200,
                RawHttpError::InvalidResponseHeader,
            ),
            (
                "200 OK\r\nContent-Length: 6\r\nContent-Encoding: br",
                200,
                RawHttpError::InvalidResponseHeader,
            ),
            (
                "200 OK\r\nContent-Length: 6\r\nContent-Encoding: identity\r\nContent-Encoding: gzip",
                200,
                RawHttpError::DuplicateResponseHeader,
            ),
            (
                "200 OK\r\nContent-Length: 9",
                200,
                RawHttpError::ResponseTooLarge,
            ),
            (
                "200 OK\r\nContent-Length: 5",
                200,
                RawHttpError::InvalidNoBodyFraming,
            ),
            ("200 OK", 200, RawHttpError::InvalidNoBodyFraming),
            (
                "200 OK\r\nTransfer-Encoding: chunked\r\nTrailer: Foo",
                200,
                RawHttpError::ResponseTrailersRejected,
            ),
        ] {
            let wire = format!("HTTP/1.1 {head}\r\nConnection: close\r\n\r\nabcdef");
            let server = ok(spawn_raw_response(wire.as_bytes()));
            let client = client(&server.endpoint);
            let request = transfer(
                origin(&client),
                &[],
                "named-fixture",
                Method::Get,
                StreamFraming::Declared(6),
            );
            let mut outcome = StreamOutcome::new();
            let mut scratch = [0xa5; 4];
            let mut sink = Sink::default();
            let failure = client
                .download_prepared(request, &mut sink, &mut scratch, &mut outcome)
                .await
                .err()
                .unwrap_or_else(|| unreachable!());
            assert_eq!(failure.phase(), DeliveryPhase::ResponseStarted);
            assert_eq!(failure.observed_status(), StatusCode::new(expected_status));
            assert_eq!(failure.error(), &StreamExecutionError::Source(cause));
            assert!(!format!("{failure:?} {failure}").contains("fixture"));
            assert_eq!(outcome.state(), StreamState::NotStarted);
            assert_eq!(sink.commits, 0);
            sink.rolled_back(StreamPartialState::Clean, &scratch);
            verify_wire(&server, Method::Get, "named-fixture");
        }
        assert!(
            other
                .accept()
                .is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock)
        );
    });
}

#[test]
fn body_failure_discards_every_staged_byte_and_preserves_delivery() {
    use StreamExecutionError::{Progress, Source};
    use StreamFraming::{Declared, ExecutorOwned};
    run_async_test(async {
        for (body, framing, cause) in [
            (
                "Content-Length: 6\r\n\r\nabc",
                ExecutorOwned,
                Source(RawHttpError::ResponseReadFailed),
            ),
            (
                "Transfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n",
                ExecutorOwned,
                Source(RawHttpError::ResponseReadFailed),
            ),
            (
                "Transfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\nX-Meta: other\r\n\r\n",
                ExecutorOwned,
                Source(RawHttpError::ResponseTrailersRejected),
            ),
            (
                "Transfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n6\r\ndefghi\r\n0\r\n\r\n",
                ExecutorOwned,
                Source(RawHttpError::ResponseTooLarge),
            ),
            (
                "Transfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\n\r\n",
                Declared(4),
                Progress(StreamProgressError::DeclaredLengthMismatch),
            ),
            (
                "Transfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\n\r\n",
                Declared(2),
                Progress(StreamProgressError::DeclaredLengthExceeded),
            ),
        ] {
            let wire = format!("HTTP/1.1 200 OK\r\n{body}");
            let server = ok(spawn_raw_response(wire.as_bytes()));
            let client = client(&server.endpoint);
            let request = transfer(origin(&client), &[], "Bearer fixture", Method::Get, framing);
            let mut scratch = [0xa5; 2];
            let mut sink = Sink::default();
            let mut outcome = StreamOutcome::new();
            let failure = client
                .download_prepared_local(
                    request,
                    &mut Local(&mut sink, Rc::new(())),
                    &mut scratch,
                    &mut outcome,
                )
                .await
                .err()
                .unwrap_or_else(|| unreachable!());
            assert_eq!(failure.phase(), DeliveryPhase::ResponseStarted);
            assert_eq!(failure.observed_status(), Some(StatusCode::OK));
            assert_eq!(failure.error(), &cause);
            assert_eq!(outcome.state(), StreamState::Failed);
            assert!(outcome.progress().bytes() > 0);
            assert_eq!(sink.commits, 0);
            sink.rolled_back(StreamPartialState::RollbackRequired, &scratch);
        }
    });
}
