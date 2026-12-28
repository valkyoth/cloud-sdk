use super::*;

pub(super) struct Source<'a>(pub Option<&'a [u8]>);

impl BlockingStreamSource for Source<'_> {
    type Error = ();

    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }

    fn read_chunk(&mut self, output: &mut [u8]) -> Result<StreamRead, ()> {
        if let Some(bytes) = self.0.take() {
            output
                .get_mut(..bytes.len())
                .ok_or(())?
                .copy_from_slice(bytes);
            return Ok(StreamRead::Chunk(bytes.len()));
        }
        Ok(StreamRead::End)
    }
}

impl AsyncStreamSource for Source<'_> {
    type Error = ();

    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }

    async fn read_chunk<'a>(&'a mut self, output: &'a mut [u8]) -> Result<StreamRead, ()> {
        BlockingStreamSource::read_chunk(self, output)
    }
}

#[derive(Default)]
pub(super) struct Sink {
    pub committed: bool,
    aborted: Option<StreamPartialState>,
    pub accepted: usize,
    stall: bool,
}

impl BlockingStreamSink for Sink {
    type Error = ();

    fn write_chunk(&mut self, input: &[u8]) -> Result<usize, ()> {
        assert!(!input.is_empty());
        self.accepted = self.accepted.saturating_add(1);
        Ok(1)
    }

    fn commit(&mut self) -> Result<(), ()> {
        self.committed = true;
        Ok(())
    }

    fn abort(&mut self, partial: StreamPartialState) {
        assert!(self.aborted.replace(partial).is_none());
    }
}

impl AsyncStreamSink for Sink {
    type Error = ();

    async fn write_chunk<'a>(&'a mut self, input: &'a [u8]) -> Result<usize, ()> {
        BlockingStreamSink::write_chunk(self, input)
    }

    async fn commit(&mut self) -> Result<(), ()> {
        if self.stall {
            core::future::pending::<()>().await;
        }
        BlockingStreamSink::commit(self)
    }

    fn abort(&mut self, partial: StreamPartialState) {
        BlockingStreamSink::abort(self, partial);
    }
}

fn download() -> Download<'static> {
    let limits = valid(StreamLimits::new(8, 8, 2, 8, 0));
    valid(Download::new(repository(), valid(Blob::of(b"abc")), limits))
}

#[test]
fn sink_hashes_only_accepted_bytes_and_commits_after_verification() {
    let download = download();
    for mode in MODES {
        for bytes in [b"abc".as_slice(), b"abd", b"ab", b"abcd"] {
            let mut source = Source(Some(bytes));
            let mut sink = Sink::default();
            let mut scratch = [0xff; 8];
            let mut outcome = StreamOutcome::new();
            let policy = download.policy();
            let result = match mode {
                Mode::Blocking => drive_blocking_stream(
                    policy,
                    &mut source,
                    &mut download.sink(&mut sink),
                    &mut scratch,
                    &mut outcome,
                ),
                Mode::Send => send(drive_async_stream(
                    policy,
                    &mut source,
                    &mut download.sink(&mut sink),
                    &mut scratch,
                    &mut outcome,
                )),
                Mode::Local => ready(drive_local_stream(
                    policy,
                    &mut source,
                    &mut download.local_sink(&mut sink),
                    &mut scratch,
                    &mut outcome,
                )),
            };
            assert_eq!(scratch, [0; 8]);
            if bytes == b"abc" {
                assert_eq!(valid(result).progress().bytes(), 3);
                assert!(sink.committed);
                assert!(sink.aborted.is_none());
                assert_eq!(sink.accepted, 3);
            } else {
                if bytes == b"abd" {
                    assert!(matches!(
                        result,
                        Err(StreamExecutionError::Sink(SinkError::Verification(
                            Error::DigestMismatch
                        )))
                    ));
                }
                assert!(result.is_err());
                assert!(!sink.committed);
                assert!(sink.aborted.is_some());
            }
        }
    }
}

#[test]
fn cancellation_during_commit_aborts_and_wipes() {
    let download = download();
    let mut source = Source(Some(b"abc"));
    let mut sink = Sink {
        stall: true,
        ..Sink::default()
    };
    let mut scratch = [0xff; 8];
    let mut outcome = StreamOutcome::new();
    {
        let mut verified = download.sink(&mut sink);
        let mut future = pin!(drive_async_stream(
            download.policy(),
            &mut source,
            &mut verified,
            &mut scratch,
            &mut outcome
        ));
        assert!(
            future
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
    }
    assert_eq!(sink.accepted, 3);
    assert!(sink.aborted.is_some());
    assert!(!sink.committed);
    assert_eq!(scratch, [0; 8]);
}

#[test]
fn transfer_checks_scope_and_framing_before_handoff() {
    let adapter = Fixture::new(&[]);
    let download = download();
    let mut scratch = [0xff; 512];
    let mut audience = [0; 512];
    let request = valid(download.request(&adapter));
    assert_eq!(
        request.target().as_str(),
        format!("/v2/team/app/blobs/{SHA}")
    );
    assert_eq!(request.method(), Method::Get);
    assert_eq!(download.policy().framing(), StreamFraming::Declared(3));
    assert_eq!(download.policy().sink_mode(), StreamSinkMode::Transactional);
    let other = valid(Repository::new(
        valid(ProjectId::new(OTHER)),
        Region::FrPar,
        NAME,
    ));
    let wrong = valid(other.destination().authentication(&mut audience)).scope();
    let mut invalid_field = [0xff; 8];
    let access = Access::staged(
        wrong,
        cloud_sdk_sanitization::SecretBuffer::new(&mut invalid_field),
    );
    let mut sink = Sink::default();
    let mut outcome = StreamOutcome::new();
    let failure =
        invalid(download.execute_blocking(&adapter, access, &mut sink, &mut scratch, &mut outcome));
    assert!(matches!(failure, DownloadError::Admission(Error::Binding)));
    assert_eq!(failure.delivery_phase(), DeliveryPhase::NotSent);
    assert_eq!(sink.aborted, Some(StreamPartialState::Clean));
    assert_eq!(invalid_field, [0; 8]);
    assert_eq!(scratch, [0; 512]);
    let limits = valid(StreamLimits::new(2, 2, 2, 8, 0));
    assert_eq!(
        invalid(Download::new(repository(), valid(Blob::of(b"abc")), limits)),
        Error::Limit
    );
    adapter.complete();
}

#[test]
fn transfer_admission_and_unpolled_drop_abort_exactly_once() {
    let adapter = Fixture::new(&[]);
    let download = download();
    for mode in MODES {
        for cancel in [false, true] {
            let mut sink = Sink::default();
            let mut scratch = [0xff; 8];
            let mut outcome = StreamOutcome::new();
            let access = Access::anonymous();
            let failure = match mode {
                Mode::Blocking => Some(invalid(download.execute_blocking(
                    &adapter,
                    access,
                    &mut sink,
                    &mut scratch,
                    &mut outcome,
                ))),
                Mode::Send => {
                    let future = download.execute_async(
                        &adapter,
                        access,
                        &mut sink,
                        &mut scratch,
                        &mut outcome,
                    );
                    if cancel {
                        drop(future);
                        None
                    } else {
                        Some(invalid(send(future)))
                    }
                }
                Mode::Local => {
                    let future = download.execute_local_async(
                        &adapter,
                        access,
                        &mut sink,
                        &mut scratch,
                        &mut outcome,
                    );
                    if cancel {
                        drop(future);
                        None
                    } else {
                        Some(invalid(ready(future)))
                    }
                }
            };
            if cancel && !matches!(mode, Mode::Blocking) {
                assert!(failure.is_none());
            } else {
                let Some(error) = failure else {
                    unreachable!("executed download must report an admission failure")
                };
                assert!(matches!(error, DownloadError::Admission(Error::Binding)));
                assert_eq!(error.delivery_phase(), DeliveryPhase::NotSent);
            }
            assert_eq!(sink.aborted, Some(StreamPartialState::Clean));
            assert!(!sink.committed);
            assert_eq!(scratch, [0; 8]);
        }
    }
}
