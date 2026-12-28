use super::*;
use core::{
    future::Future,
    task::{Context, Poll, Waker},
};

fn stalled(future: impl Future) {
    let mut f = core::pin::pin!(future);
    assert!(matches!(
        f.as_mut().poll(&mut Context::from_waker(Waker::noop())),
        Poll::Pending
    ));
}

#[test]
fn unpolled_attempts_clear_storage_and_abort_a_clean_sink() {
    let mut host = [0; MAX_ENDPOINT_HOST_BYTES];
    let put = origin(false, &mut host);
    let mut bucket = [0; MAX_ENDPOINT_HOST_BYTES];
    let get = origin(true, &mut bucket);
    let upload = Probe::new(put, Method::Put, PUT);
    let download = Probe::new(get, Method::Get, GET);
    for local in [false, true] {
        let response = upload_url(false, PUT, None);
        let mut source = ok(StreamFixtureSource::new(CHUNKS));
        let call = ok(response.approve_archive_upload(review(put, PUT), &mut source, HASH, cost()));
        let mut storage = [0xa5; 8];
        if local {
            drop(call.execute_local_async(&upload, &NOW, &mut storage));
        } else {
            drop(call.execute_async(&upload, &NOW, &mut storage));
        }
        assert_eq!(storage, [0; 8]);
        assert_eq!(source.observations(), 0);
        let response = download_url(true, GET, None);
        let call = ok(response.approve_archive_download(review(get, GET), Some(HASH), cost()));
        let mut bytes = [0; 7];
        let mut sink = ok(StreamFixtureSink::new(&mut bytes, 1));
        let mut outcome = StreamOutcome::new();
        storage.fill(0xa5);
        if local {
            drop(call.execute_local_async(&download, &NOW, &mut sink, &mut storage, &mut outcome));
        } else {
            drop(call.execute_async(&download, &NOW, &mut sink, &mut storage, &mut outcome));
        }
        assert_eq!(sink.aborted_with(), Some(StreamPartialState::Clean));
        assert_eq!(outcome.state(), StreamState::NotStarted);
        assert_eq!(storage, [0; 8]);
    }
    assert_eq!(upload.calls(), 0);
    assert_eq!(download.calls(), 0);
}

#[test]
fn admission_clock_is_sampled_at_dispatch_including_delayed_poll() {
    use core::sync::atomic::{AtomicU32, Ordering};
    let mut host = [0; MAX_ENDPOINT_HOST_BYTES];
    let destination = origin(true, &mut host);
    let probe = Probe::new(destination, Method::Get, GET);
    for mode in 0..3 {
        for expired in [4, 10, 3600] {
            let time = AtomicU32::new(6);
            let clock =
                || PermitTimestamp::from_seconds(START + u64::from(time.load(Ordering::Acquire)));
            let response = download_url(true, GET, None);
            let call =
                ok(response.approve_archive_download(review(destination, GET), None, cost()));
            let mut output = [0; 7];
            let mut sink = ok(StreamFixtureSink::new(&mut output, 1));
            let mut storage = [0xa5; 5];
            let mut outcome = StreamOutcome::new();
            let result = match mode {
                0 => {
                    time.store(expired, Ordering::Release);
                    call.execute_blocking(&probe, &clock, &mut sink, &mut storage, &mut outcome)
                }
                1 => {
                    let future =
                        call.execute_async(&probe, &clock, &mut sink, &mut storage, &mut outcome);
                    time.store(expired, Ordering::Release);
                    send(future)
                }
                _ => {
                    let future = call.execute_local_async(
                        &probe,
                        &clock,
                        &mut sink,
                        &mut storage,
                        &mut outcome,
                    );
                    time.store(expired, Ordering::Release);
                    ready(future)
                }
            };
            let error = ok(result.err().ok_or(()));
            assert_eq!(error.phase(), DeliveryPhase::NotSent);
            assert_eq!(*error.error(), ArchiveError::Validity);
            assert_eq!(outcome.state(), StreamState::NotStarted);
            assert_eq!(sink.aborted_with(), Some(StreamPartialState::Clean));
            assert_eq!(storage, [0; 5]);
        }
    }
    assert_eq!(probe.calls(), 0);
}

#[derive(Default)]
struct Paused {
    count: usize,
    aborts: usize,
}

impl AsyncStreamSource for Paused {
    type Error = ();
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    async fn read_chunk<'a>(&'a mut self, output: &'a mut [u8]) -> Result<StreamRead, ()> {
        output.fill(0xcc);
        self.count = self.count.saturating_add(1);
        if self.count == 1 {
            return Ok(StreamRead::Chunk(1));
        }
        core::future::pending().await
    }
}

impl AsyncStreamSink for Paused {
    type Error = ();
    async fn write_chunk<'a>(&'a mut self, input: &'a [u8]) -> Result<usize, ()> {
        self.count = self.count.saturating_add(input.len());
        Ok(input.len())
    }
    async fn commit(&mut self) -> Result<(), ()> {
        core::future::pending().await
    }
    fn abort(&mut self, partial: StreamPartialState) {
        assert_eq!(partial, StreamPartialState::RollbackRequired);
        self.aborts = self.aborts.saturating_add(1);
    }
}

#[test]
fn cancellation_during_source_and_sink_commit_aborts_exactly_once() {
    let mut host = [0; MAX_ENDPOINT_HOST_BYTES];
    let put = origin(false, &mut host);
    let mut bucket = [0; MAX_ENDPOINT_HOST_BYTES];
    let get = origin(true, &mut bucket);
    let upload = Probe::new(put, Method::Put, PUT);
    let download = Probe::new(get, Method::Get, GET);
    for local in [false, true] {
        let response = upload_url(false, PUT, None);
        let mut source = Paused::default();
        let call = ok(response.approve_archive_upload(review(put, PUT), &mut source, HASH, cost()));
        let mut storage = [0xa5; 5];
        if local {
            stalled(call.execute_local_async(&upload, &NOW, &mut storage));
        } else {
            stalled(call.execute_async(&upload, &NOW, &mut storage));
        }
        assert_eq!(storage, [0; 5]);
        assert_eq!(source.count, 2);
        let response = download_url(true, GET, None);
        let call = ok(response.approve_archive_download(review(get, GET), Some(HASH), cost()));
        let mut sink = Paused::default();
        let mut outcome = StreamOutcome::new();
        if local {
            stalled(call.execute_local_async(
                &download,
                &NOW,
                &mut sink,
                &mut storage,
                &mut outcome,
            ));
        } else {
            stalled(call.execute_async(&download, &NOW, &mut sink, &mut storage, &mut outcome));
        }
        assert_eq!(storage, [0; 5]);
        assert_eq!(outcome.state(), StreamState::Cancelled);
        assert_eq!(sink.count, 7);
        assert_eq!(sink.aborts, 1);
    }
    assert_eq!(upload.calls(), 2);
    assert_eq!(download.calls(), 2);
}

struct Local<T>(T, alloc::rc::Rc<core::cell::Cell<bool>>);

impl LocalAsyncStreamSource for Local<StreamFixtureSource<'_>> {
    type Error = cloud_sdk_testkit::StreamFixtureError;
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    async fn read_chunk_local<'a>(
        &'a mut self,
        output: &'a mut [u8],
    ) -> Result<StreamRead, Self::Error> {
        self.1.set(true);
        self.0.read_chunk_local(output).await
    }
}

impl LocalAsyncStreamSink for Local<StreamFixtureSink<'_>> {
    type Error = cloud_sdk_testkit::StreamFixtureError;
    async fn write_chunk_local<'a>(&'a mut self, input: &'a [u8]) -> Result<usize, Self::Error> {
        self.0.write_chunk_local(input).await
    }
    async fn commit_local(&mut self) -> Result<(), Self::Error> {
        self.1.set(true);
        self.0.commit_local().await
    }
    fn abort_local(&mut self, partial: StreamPartialState) {
        self.0.abort_local(partial);
    }
}

#[test]
fn local_transfers_do_not_require_send() {
    let mut buffer = [0; MAX_ENDPOINT_HOST_BYTES];
    let destination = origin(false, &mut buffer);
    let probe = Probe::new(destination, Method::Put, PUT);
    let observed = alloc::rc::Rc::new(core::cell::Cell::new(false));
    let mut source = Local(ok(StreamFixtureSource::new(CHUNKS)), observed.clone());
    let call = ok(upload_url(false, PUT, None).approve_archive_upload(
        review(destination, PUT),
        &mut source,
        HASH,
        cost(),
    ));
    let mut scratch = [0xa5; 5];
    ok(ready(call.execute_local_async(&probe, &NOW, &mut scratch)));
    assert_eq!(scratch, [0; 5]);
    assert!(observed.replace(false));

    let mut host = [0; MAX_ENDPOINT_HOST_BYTES];
    let destination = origin(true, &mut host);
    let probe = Probe::new(destination, Method::Get, GET);
    let call = ok(download_url(true, GET, None).approve_archive_download(
        review(destination, GET),
        Some(HASH),
        cost(),
    ));
    let mut bytes = [0; 7];
    let mut sink = Local(ok(StreamFixtureSink::new(&mut bytes, 1)), observed.clone());
    let mut outcome = StreamOutcome::new();
    ok(ready(call.execute_local_async(
        &probe,
        &NOW,
        &mut sink,
        &mut scratch,
        &mut outcome,
    )));
    assert!(observed.get());
    assert_eq!(bytes, BYTES);
    assert_eq!(scratch, [0; 5]);
}
