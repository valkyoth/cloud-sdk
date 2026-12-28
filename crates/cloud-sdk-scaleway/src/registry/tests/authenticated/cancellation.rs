use super::*;

fn cancel(future: impl Future, unpolled: bool) {
    if !unpolled {
        let mut future = pin!(future);
        // Allow the stream driver's cooperative yields; the fixture records the actual stop.
        let mut cx = Context::from_waker(Waker::noop());
        for _ in 0..8 {
            assert!(future.as_mut().poll(&mut cx).is_pending());
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pause {
    Unpolled,
    BeforeDriver,
    Write,
    Commit,
}

struct PendingSink {
    pause: Pause,
    tentative: alloc::vec::Vec<u8>,
    aborted: Option<(StreamPartialState, usize)>,
    committing: bool,
}

impl AsyncStreamSink for PendingSink {
    type Error = ();

    async fn write_chunk<'a>(&'a mut self, input: &'a [u8]) -> Result<usize, ()> {
        assert_eq!(input, b"abc");
        self.tentative.extend_from_slice(input);
        if self.pause == Pause::Write {
            core::future::pending::<()>().await;
        }
        Ok(input.len())
    }

    async fn commit(&mut self) -> Result<(), ()> {
        assert!(self.pause == Pause::Commit);
        assert_eq!(self.tentative, b"abc");
        self.committing = true;
        core::future::pending().await
    }

    fn abort(&mut self, partial: StreamPartialState) {
        let previous = self.aborted.replace((partial, self.tentative.len()));
        assert!(previous.is_none());
        self.tentative.clear();
    }
}

#[test]
fn staged_pull_falls_back_to_clean_abort_only_before_the_driver_touches_the_sink() {
    let blob = valid(Blob::of(b"abc"));
    for local in [false, true] {
        for pause in [
            Pause::Unpolled,
            Pause::BeforeDriver,
            Pause::Write,
            Pause::Commit,
        ] {
            let mut adapter = Fixture::new(&[]);
            adapter.wait_before_download = pause == Pause::BeforeDriver;
            let mut sink = PendingSink {
                pause,
                tentative: alloc::vec::Vec::new(),
                aborted: None,
                committing: false,
            };
            let mut audience = [0; 512];
            let mut field = *b"Bearer fixture";
            let auth = access(&mut audience, &mut field);
            let mut scratch = [0xff; 8];
            let mut outcome = StreamOutcome::new();
            let download = valid(Download::new(repository(), blob, limits()));
            let unpolled = pause == Pause::Unpolled;
            if local {
                cancel(
                    download.execute_local_async(
                        &adapter,
                        auth,
                        &mut sink,
                        &mut scratch,
                        &mut outcome,
                    ),
                    unpolled,
                );
            } else {
                cancel(
                    download.execute_async(&adapter, auth, &mut sink, &mut scratch, &mut outcome),
                    unpolled,
                );
            }
            if matches!(pause, Pause::Unpolled | Pause::BeforeDriver) {
                assert_eq!(outcome.state(), StreamState::NotStarted);
                assert_eq!(sink.aborted, Some((StreamPartialState::Clean, 0)));
            } else {
                assert_eq!(outcome.state(), StreamState::Cancelled);
                assert_eq!(
                    outcome.partial_state(),
                    StreamPartialState::RollbackRequired
                );
                assert_eq!(
                    sink.aborted,
                    Some((StreamPartialState::RollbackRequired, 3))
                );
            }
            assert_eq!(sink.committing, pause == Pause::Commit);
            assert_eq!(
                outcome.progress().bytes(),
                if sink.committing { 3 } else { 0 }
            );
            assert!(sink.tentative.is_empty());
            assert_eq!(
                adapter.transfers.load(Ordering::Relaxed),
                usize::from(!unpolled)
            );
            assert_eq!(field, [0; 14]);
            assert_eq!(scratch, [0; 8]);
            adapter.complete();
        }
    }
}

struct PendingSource<'a> {
    prefix: &'a [u8],
    reads: u8,
}

impl AsyncStreamSource for PendingSource<'_> {
    type Error = ();

    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }

    async fn read_chunk<'a>(&'a mut self, output: &'a mut [u8]) -> Result<StreamRead, ()> {
        self.reads = self.reads.saturating_add(1);
        if self.reads == 1 && !self.prefix.is_empty() {
            let len = self.prefix.len();
            output
                .get_mut(..len)
                .ok_or(())?
                .copy_from_slice(self.prefix);
            return Ok(StreamRead::Chunk(len));
        }
        output.fill(0xa5);
        core::future::pending().await
    }
}

fn cancel_push<R: Send>(
    call: StreamCall<'_, '_, Fixture<'_>, PendingSource<'_>, R>,
    local: bool,
    unpolled: bool,
) {
    let mut audience = [0; 512];
    let mut field = *b"Bearer fixture";
    let auth = access(&mut audience, &mut field);
    let mut scratch = [0xff; 8];
    if local {
        cancel(call.execute_local_async(auth, &mut scratch), unpolled);
    } else {
        cancel(call.execute_async(auth, &mut scratch), unpolled);
    }
    assert_eq!(field, [0; 14]);
    assert_eq!(scratch, [0; 8]);
}

#[test]
fn staged_patch_and_final_put_do_not_advance_without_checked_eof() {
    let path = format!("/v2/team/app/blobs/uploads/{ID}");
    let blob = valid(Blob::of(b"abc"));
    for local in [false, true] {
        for finish in [false, true] {
            let full = if finish { b"abc".as_slice() } else { b"ab" };
            for prefix in [None, Some(b"".as_slice()), Some(b"a"), Some(full)] {
                let adapter = Fixture::new(&[]);
                let client = adapter.client();
                let upload = valid(Upload::start(repository(), blob, &path, None));
                let mut source = PendingSource {
                    prefix: prefix.unwrap_or_default(),
                    reads: 0,
                };
                if finish {
                    let write = valid(client.finish_stream(upload, &mut source, limits()));
                    cancel_push(
                        write.confirm_mutation_and_cost(approval()),
                        local,
                        prefix.is_none(),
                    );
                } else {
                    let write = valid(client.append_stream(upload, 2, &mut source, limits()));
                    cancel_push(
                        write.confirm_mutation_and_cost(approval()),
                        local,
                        prefix.is_none(),
                    );
                }
                let reads = prefix.map_or(0, |bytes| if bytes.is_empty() { 1 } else { 2 });
                assert_eq!(source.reads, reads);
                assert_eq!(
                    adapter.transfers.load(Ordering::Relaxed),
                    usize::from(prefix.is_some())
                );
                adapter.complete();
            }
        }
    }
}
