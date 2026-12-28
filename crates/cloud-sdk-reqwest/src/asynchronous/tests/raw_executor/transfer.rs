use super::{build_raw_loopback, policy, run_async_test};
use crate::asynchronous::{RawAsyncClient, RawHttpError};
use crate::shared::transfer_tests::*;
use crate::test_server::{spawn, spawn_raw_response};
use cloud_sdk::{Method, transport::*};
use core::future::Future;
use std::{rc::Rc, time::Duration};

mod cancellation;
mod failures;

#[test]
fn concurrent_transfers_keep_their_own_authority_and_companion_headers() {
    run_async_test(async {
        let server = ok(crate::test_server::spawn_concurrent_pair(
            "200 OK", b"abcdef",
        ));
        let client = client(&server.endpoint);
        let tasks = [("named-fixture", "one"), ("Bearer fixture", "two")].map(|(value, id)| {
            let client = client.clone();
            tokio::spawn(async move {
                let mut scratch = [0xa5; 2];
                let mut outcome = StreamOutcome::new();
                let mut sink = Sink::default();
                let fields = [ok(RequestHeader::new("x-id", id))];
                let prepared = transfer(
                    origin(&client),
                    &fields,
                    value,
                    Method::Get,
                    StreamFraming::Declared(6),
                );
                ok(client
                    .download_prepared(prepared, &mut sink, &mut scratch, &mut outcome)
                    .await);
                sink.verify(outcome, &scratch);
            })
        });
        for task in tasks {
            ok(task.await);
        }
        let mut named = 0;
        for _ in 0..2 {
            let bytes = ok(server.request.recv_timeout(Duration::from_secs(2))).bytes;
            let wire = ok(core::str::from_utf8(&bytes));
            let one = wire.contains("x-id: one\r\n");
            named += usize::from(one);
            assert_eq!(wire.contains("x-auth-token: named-fixture\r\n"), one);
            assert_eq!(wire.contains("authorization: Bearer fixture\r\n"), !one);
            assert_eq!(wire.contains("x-id: two\r\n"), !one);
        }
        assert_eq!(named, 1);
    });
}

fn client(endpoint: &str) -> RawAsyncClient {
    build_raw_loopback(endpoint).unwrap_or_else(|| unreachable!())
}

fn response_policy() -> RawResponsePolicy<'static> {
    policy(2).unwrap_or_else(|| unreachable!())
}

#[test]
fn ranged_patch_preserves_declared_length_and_endpoints() {
    run_async_test(async {
        for local in [false, true] {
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
            let mut source = Source::new();
            let mut scratch = [0; 4];
            if local {
                ok(client
                    .upload_prepared_local(
                        prepared,
                        response_policy(),
                        &mut Local(&mut source, Rc::new(())),
                        &mut scratch,
                        response.writer(),
                    )
                    .await);
            } else {
                ok(send(client.upload_prepared(
                    prepared,
                    response_policy(),
                    &mut source,
                    &mut scratch,
                    response.writer(),
                ))
                .await);
            }
            verify_wire(&server, Method::Patch, "Bearer fixture");
        }
    });
}

fn send<F: Future + Send>(f: F) -> F {
    f
}

impl AsyncStreamSource for Source {
    type Error = ();
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    async fn read_chunk<'a>(&'a mut self, output: &'a mut [u8]) -> Result<StreamRead, ()> {
        tokio::task::yield_now().await;
        BlockingStreamSource::read_chunk(self, output)
    }
}

impl AsyncStreamSink for Sink {
    type Error = &'static str;
    async fn write_chunk<'a>(&'a mut self, input: &'a [u8]) -> Result<usize, Self::Error> {
        tokio::task::yield_now().await;
        BlockingStreamSink::write_chunk(self, input)
    }
    async fn commit(&mut self) -> Result<(), Self::Error> {
        tokio::task::yield_now().await;
        BlockingStreamSink::commit(self)
    }
    fn abort(&mut self, partial: StreamPartialState) {
        BlockingStreamSink::abort(self, partial);
    }
}

struct Local<'a, T>(&'a mut T, Rc<()>);

impl LocalAsyncStreamSource for Local<'_, Source> {
    type Error = ();
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    async fn read_chunk_local<'a>(&'a mut self, output: &'a mut [u8]) -> Result<StreamRead, ()> {
        assert_eq!(Rc::strong_count(&self.1), 1);
        AsyncStreamSource::read_chunk(self.0, output).await
    }
}

impl LocalAsyncStreamSink for Local<'_, Sink> {
    type Error = &'static str;
    async fn write_chunk_local<'a>(&'a mut self, input: &'a [u8]) -> Result<usize, Self::Error> {
        assert_eq!(Rc::strong_count(&self.1), 1);
        AsyncStreamSink::write_chunk(self.0, input).await
    }
    async fn commit_local(&mut self) -> Result<(), Self::Error> {
        AsyncStreamSink::commit(self.0).await
    }
    fn abort_local(&mut self, partial: StreamPartialState) {
        AsyncStreamSink::abort(self.0, partial);
    }
}

#[test]
fn prepared_upload_and_download_send_exactly_one_credential_in_both_async_modes() {
    run_async_test(async {
        for local in [false, true] {
            for auth in AUTH {
                let fields = fields(auth);
                let server = ok(spawn(
                    "200 OK",
                    &[("Content-Type", "application/json")],
                    b"{}",
                    Duration::ZERO,
                ));
                let upload = client(&server.endpoint);
                let mut scratch = [0xa5; 4];
                let mut source = Source::new();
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
                let result = if local {
                    upload
                        .upload_prepared_local(
                            prepared,
                            response_policy(),
                            &mut Local(&mut source, Rc::new(())),
                            &mut scratch,
                            response.writer(),
                        )
                        .await
                } else {
                    send(upload.upload_prepared(
                        prepared,
                        response_policy(),
                        &mut source,
                        &mut scratch,
                        response.writer(),
                    ))
                    .await
                };
                ok(result);
                assert_eq!(source.reads, 4);
                assert_eq!(scratch, [0; 4]);
                ok(response.with_response(|value| assert_eq!(value.body(), b"{}")));
                verify_wire(&server, Method::Put, auth);

                let server = ok(spawn_raw_response(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Encoding: identity\r\n\r\n3\r\nabc\r\n3\r\ndef\r\n0\r\n\r\n"));
                let download = client(&server.endpoint);
                let mut sink = Sink::default();
                let mut outcome = StreamOutcome::new();
                scratch.fill(0xa5);
                let prepared = transfer(
                    origin(&download),
                    &fields,
                    auth,
                    Method::Get,
                    StreamFraming::ExecutorOwned,
                );
                let result = if local {
                    download
                        .download_prepared_local(
                            prepared,
                            &mut Local(&mut sink, Rc::new(())),
                            &mut scratch,
                            &mut outcome,
                        )
                        .await
                } else {
                    send(download.download_prepared(
                        prepared,
                        &mut sink,
                        &mut scratch,
                        &mut outcome,
                    ))
                    .await
                };
                ok(result);
                sink.verify(outcome, &scratch);
                verify_wire(&server, Method::Get, auth);
            }
        }
    });
}

#[test]
fn unpolled_drops_arm_scratch_response_and_abort_cleanup_in_both_async_modes() {
    let client = client("http://127.0.0.1:1/v1");
    for local in [false, true] {
        let mut scratch = [0xa5; 4];
        let mut outcome = StreamOutcome::new();
        let mut sink = Sink::default();
        if local {
            drop(client.download_prepared_local(
                get(&client),
                &mut Local(&mut sink, Rc::new(())),
                &mut scratch,
                &mut outcome,
            ));
        } else {
            drop(client.download_prepared(get(&client), &mut sink, &mut scratch, &mut outcome));
        }
        sink.rolled_back(StreamPartialState::Clean, &scratch);
        assert_eq!(outcome.state(), StreamState::NotStarted);
        let mut source = Source::new();
        let mut body = [0xa5; 16];
        let mut headers = [0xa5; 64];
        let mut response = ResponseBuffer::new(&mut body, 16, &mut headers);
        scratch.fill(0xa5);
        let fields = fields("named-fixture");
        let prepared = transfer(
            origin(&client),
            &fields,
            "named-fixture",
            Method::Put,
            StreamFraming::Declared(6),
        );
        if local {
            drop(client.upload_prepared_local(
                prepared,
                response_policy(),
                &mut Local(&mut source, Rc::new(())),
                &mut scratch,
                response.writer(),
            ));
        } else {
            drop(client.upload_prepared(
                prepared,
                response_policy(),
                &mut source,
                &mut scratch,
                response.writer(),
            ));
        }
        assert_eq!(source.reads, 0);
        assert_eq!(scratch, [0; 4]);
        assert!(!response.writer().is_committed());
        drop(response);
        assert_eq!(body, [0; 16]);
        assert_eq!(headers, [0; 64]);
    }
}
