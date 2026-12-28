use super::*;
use core::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
pub(super) struct Trace {
    reads: AtomicUsize,
    drops: AtomicUsize,
}
impl Trace {
    pub(super) fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
    pub(super) fn drops(&self) -> usize {
        self.drops.load(Ordering::SeqCst)
    }
}

pub(in crate::generative::tests) struct Source<'a> {
    pub(super) remaining: &'a [u8],
    pub(super) trace: &'a Trace,
    pub(super) end: End,
}

#[derive(Clone, Copy, Default)]
pub(super) enum End {
    #[default]
    Clean,
    Pending,
    Wait,
    Fail,
    Empty,
    Overflow,
}
impl Drop for Source<'_> {
    fn drop(&mut self) {
        self.trace.drops.fetch_add(1, Ordering::SeqCst);
    }
}

impl BlockingStreamSource for Source<'_> {
    type Error = ();
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    fn read_chunk(&mut self, chunk: &mut [u8]) -> Result<StreamRead, ()> {
        self.trace.reads.fetch_add(1, Ordering::SeqCst);
        if self.remaining.is_empty() {
            return match self.end {
                End::Clean => Ok(StreamRead::End),
                End::Wait => Ok(StreamRead::Wait),
                End::Fail => Err(()),
                End::Empty => Ok(StreamRead::Chunk(0)),
                End::Overflow => Ok(StreamRead::Chunk(usize::MAX)),
                End::Pending => unreachable!(),
            };
        }
        let n = chunk.len().min(self.remaining.len());
        let Some((head, tail)) = self.remaining.split_at_checked(n) else {
            unreachable!()
        };
        chunk
            .get_mut(..n)
            .unwrap_or_else(|| unreachable!())
            .copy_from_slice(head);
        self.remaining = tail;
        Ok(StreamRead::Chunk(n))
    }
}
impl AsyncStreamSource for Source<'_> {
    type Error = ();
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    async fn read_chunk<'a>(&'a mut self, chunk: &'a mut [u8]) -> Result<StreamRead, ()> {
        if self.remaining.is_empty() && matches!(self.end, End::Pending) {
            chunk.fill(1);
            core::future::pending::<()>().await;
        }
        BlockingStreamSource::read_chunk(self, chunk)
    }
}
impl<'a> AuthorizedEventExchange for Wire<'a> {
    type Source = Source<'a>;
    fn into_source(self) -> Option<Self::Source> {
        assert_eq!(self.count(), 1);
        assert_eq!(self.status, StatusCode::OK);
        self.stream
    }
}
