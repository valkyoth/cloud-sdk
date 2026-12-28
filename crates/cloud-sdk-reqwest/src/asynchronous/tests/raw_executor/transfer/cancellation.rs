use super::*;
use crate::asynchronous::{HttpsEndpoint, RawAsyncClientBuilder, RequestTimeouts, UserAgent};
use crate::test_server::spawn_raw_split;
use core::{
    future::{pending, poll_fn},
    task::Poll,
};
use std::sync::atomic::{AtomicBool, Ordering};

struct Suspended<'a> {
    sink: Sink,
    at_commit: bool,
    suspended: &'a AtomicBool,
}

impl AsyncStreamSink for Suspended<'_> {
    type Error = &'static str;
    async fn write_chunk<'a>(&'a mut self, input: &'a [u8]) -> Result<usize, Self::Error> {
        let accepted = BlockingStreamSink::write_chunk(&mut self.sink, input)?;
        if !self.at_commit {
            self.suspended.store(true, Ordering::Release);
            return pending().await;
        }
        Ok(accepted)
    }

    async fn commit(&mut self) -> Result<(), Self::Error> {
        self.suspended.store(true, Ordering::Release);
        pending().await
    }

    fn abort(&mut self, partial: StreamPartialState) {
        BlockingStreamSink::abort(&mut self.sink, partial);
    }
}

fn short_deadline(endpoint: &str) -> RawAsyncClient {
    ok(RawAsyncClientBuilder::new(
        ok(HttpsEndpoint::local_http(endpoint)),
        ok(UserAgent::new("transfer-test/1")),
        ok(RequestTimeouts::new(
            Duration::from_millis(300),
            Duration::from_millis(150),
        )),
    )
    .build_for_loopback())
}

async fn cancel_when_suspended(future: impl Future, suspended: &AtomicBool) {
    let mut future = core::pin::pin!(future);
    poll_fn(|cx| {
        assert!(future.as_mut().poll(cx).is_pending());
        if suspended.load(Ordering::Acquire) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
}

#[test]
fn drop_and_deadline_abort_during_both_write_and_commit() {
    run_async_test(async {
        for at_commit in [false, true] {
            for cancel in [false, true] {
                let server = ok(spawn("200 OK", &[], b"abcdef", Duration::ZERO));
                let client = short_deadline(&server.endpoint);
                let mut outcome = StreamOutcome::new();
                let mut scratch = [0xa5; 2];
                let suspended = AtomicBool::new(false);
                let mut sink = Suspended {
                    sink: Sink::default(),
                    at_commit,
                    suspended: &suspended,
                };
                if cancel {
                    let future = client.download_prepared(
                        get(&client),
                        &mut sink,
                        &mut scratch,
                        &mut outcome,
                    );
                    cancel_when_suspended(future, &suspended).await;
                    assert_eq!(outcome.state(), StreamState::Cancelled);
                } else {
                    let failure = client
                        .download_prepared_local(
                            get(&client),
                            &mut sink,
                            &mut scratch,
                            &mut outcome,
                        )
                        .await;
                    assert_eq!(
                        failure.err(),
                        Some(TransportFailure::response_started_with_status(
                            StatusCode::OK,
                            StreamExecutionError::Source(RawHttpError::TimedOut)
                        ))
                    );
                    assert_eq!(outcome.state(), StreamState::Failed);
                }
                assert!(suspended.load(Ordering::Acquire));
                assert_eq!(
                    outcome.partial_state(),
                    StreamPartialState::RollbackRequired
                );
                assert_eq!(outcome.progress().bytes(), if at_commit { 6 } else { 0 });
                sink.sink
                    .rolled_back(StreamPartialState::RollbackRequired, &scratch);
            }
        }
    });
}

#[test]
fn original_deadline_also_bounds_a_stalled_network_frame() {
    run_async_test(async {
        let server = ok(spawn_raw_split(
            b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nabc",
            b"def",
            Duration::from_millis(600),
        ));
        let client = short_deadline(&server.endpoint);
        let mut outcome = StreamOutcome::new();
        let mut scratch = [0xa5; 2];
        let mut sink = Sink::default();
        let failure = client
            .download_prepared(get(&client), &mut sink, &mut scratch, &mut outcome)
            .await;
        assert_eq!(
            failure.err(),
            Some(TransportFailure::response_started_with_status(
                StatusCode::OK,
                StreamExecutionError::Source(RawHttpError::TimedOut)
            ))
        );
        assert_eq!(outcome.progress().bytes(), 3);
        assert_eq!(outcome.state(), StreamState::Failed);
        sink.rolled_back(StreamPartialState::RollbackRequired, &scratch);
    });
}
