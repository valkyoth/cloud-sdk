use super::*;
use alloc::rc::Rc;
use cloud_sdk_testkit::StreamFixtureError;

struct Local<T>(T, Rc<()>);

impl LocalAsyncStreamSource for Local<StreamFixtureSource<'_>> {
    type Error = StreamFixtureError;
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    async fn read_chunk_local<'a>(
        &'a mut self,
        output: &'a mut [u8],
    ) -> Result<StreamRead, Self::Error> {
        assert_eq!(Rc::strong_count(&self.1), 1);
        AsyncStreamSource::read_chunk(&mut self.0, output).await
    }
}

impl LocalAsyncStreamSink for Local<StreamFixtureSink<'_>> {
    type Error = StreamFixtureError;
    async fn write_chunk_local<'a>(&'a mut self, input: &'a [u8]) -> Result<usize, Self::Error> {
        assert_eq!(Rc::strong_count(&self.1), 1);
        AsyncStreamSink::write_chunk(&mut self.0, input).await
    }
    async fn commit_local(&mut self) -> Result<(), Self::Error> {
        AsyncStreamSink::commit(&mut self.0).await
    }
    fn abort_local(&mut self, partial: StreamPartialState) {
        AsyncStreamSink::abort(&mut self.0, partial);
    }
}

#[test]
fn local_only_callbacks_work_without_a_send_bound() {
    let fields = headers();
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let upload = Plan::new(registry(), &mut audience, PATH, Method::Put, &fields, &[]);
    let snapshot = upload.snapshot(bearer());
    let mut source = Local(ok(StreamFixtureSource::new(&[b"data"])), Rc::new(()));
    let mut scratch = [0xa5; 8];
    let response = ResponseBuffer::new(&mut [], 0, &mut []);
    let call = upload.call(TransferAuth::registry_bearer(&snapshot));
    ok(ready(call.upload_local(
        &Probe::new(&upload, BEARER),
        NOW,
        &mut source,
        &mut scratch,
        response,
    )));
    assert_eq!(source.0.observations(), 2);
    let mut other = [0; MAX_SCOPE_VALUE_BYTES];
    let download = Plan::get(&mut other);
    let mut storage = [0; 8];
    let mut sink = Local(ok(StreamFixtureSink::new(&mut storage, 1)), Rc::new(()));
    let call = download.call(TransferAuth::registry_bearer(&snapshot));
    ok(ready(call.download_local(
        &Probe::new(&download, BEARER),
        NOW,
        &mut sink,
        &mut scratch,
        &mut StreamOutcome::new(),
    )));
    assert_eq!(sink.0.bytes(), b"data");
}

#[test]
fn sink_failure_preserves_cause_and_never_commits_partial_data() {
    let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
    let plan = Plan::get(&mut audience);
    let owner = plan.owner(bearer());
    let held = ok(owner.snapshot(plan.scope, NOW));
    let client = Probe::new(&plan, BEARER);
    let mut storage = [0; 8];
    let mut sink = ok(ok(StreamFixtureSink::new(&mut storage, 1)).with_fault_at_write(2));
    let mut outcome = StreamOutcome::new();
    let mut scratch = [0xa5; 4];
    let call = plan.call(TransferAuth::registry_bearer(&held));
    let failure = call
        .download_blocking(&client, NOW, &mut sink, &mut scratch, &mut outcome)
        .err()
        .unwrap_or_else(|| unreachable!());
    assert_eq!(failure.observed_status(), Some(StatusCode::OK));
    assert_eq!(
        failure.into_error(),
        TransferFailure::Execution(StreamExecutionError::Sink(
            StreamFixtureError::InjectedSinkFault
        ))
    );
    assert_eq!(
        sink.aborted_with(),
        Some(StreamPartialState::RollbackRequired)
    );
    assert!(!sink.is_committed());
    assert_eq!(outcome.state(), StreamState::Failed);
    assert_eq!(scratch, [0; 4]);
    assert_eq!(owner.status().1, CredentialAttemptStatus::Open);
}
