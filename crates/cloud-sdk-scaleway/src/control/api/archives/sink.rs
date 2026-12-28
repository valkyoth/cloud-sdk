use super::{ArchiveError, source::digest};
use cloud_sdk::transport::{
    AsyncStreamSink, BlockingStreamSink, LocalAsyncStreamSink, StreamPartialState,
};
use sha2::{Digest, Sha256};

// Arm cleanup before constructing a future. Once handed off the executor
// normally aborts this adapter; Drop also covers an unpolled or early return.
pub(super) struct Sink<'a, D, const LOCAL: bool> {
    inner: &'a mut D,
    remaining: Option<u64>,
    hash: Option<(Sha256, [u8; 32])>,
    abort: Option<fn(&mut D, StreamPartialState)>,
    partial: StreamPartialState,
    pub(super) committed: bool,
}

impl<'a, D, const LOCAL: bool> Sink<'a, D, LOCAL> {
    pub(super) fn new(
        inner: &'a mut D,
        size: u64,
        expected: Option<[u8; 32]>,
        abort: fn(&mut D, StreamPartialState),
    ) -> Self {
        Self {
            inner,
            remaining: Some(size),
            hash: expected.map(|value| (Sha256::new(), value)),
            abort: Some(abort),
            partial: StreamPartialState::Clean,
            committed: false,
        }
    }

    fn begin(&mut self, input: &[u8]) -> Result<(), ArchiveError> {
        let remaining = self.remaining.ok_or(ArchiveError::Sink)?;
        if self.abort.is_none()
            || u64::try_from(input.len()).map_err(|_| ArchiveError::Limit)? > remaining
        {
            return Err(ArchiveError::Sink);
        }
        self.partial = StreamPartialState::RollbackRequired;
        Ok(())
    }

    fn record(&mut self, input: &[u8], accepted: usize) -> Result<usize, ArchiveError> {
        let bytes = input.get(..accepted).ok_or(ArchiveError::Sink)?;
        let n = u64::try_from(accepted).map_err(|_| ArchiveError::Limit)?;
        let remaining = self.remaining.as_mut().ok_or(ArchiveError::Sink)?;
        *remaining = remaining.checked_sub(n).ok_or(ArchiveError::Sink)?;
        if let Some((hash, _)) = &mut self.hash {
            hash.update(bytes);
        }
        Ok(accepted)
    }

    fn verify(&mut self) -> Result<(), ArchiveError> {
        // A second commit must not bypass a previous digest or commit error.
        if self.abort.is_none() || self.remaining.take() != Some(0) {
            return Err(ArchiveError::Sink);
        }
        if let Some((hash, expected)) = self.hash.take() {
            digest(hash, &expected)?;
        }
        Ok(())
    }

    fn finish(&mut self) {
        self.abort = None;
        self.committed = true;
    }

    fn rollback(&mut self, partial: StreamPartialState) {
        if let Some(abort) = self.abort.take() {
            let state = if partial == StreamPartialState::Clean {
                self.partial
            } else {
                partial
            };
            abort(self.inner, state);
        }
    }
}

impl<D, const LOCAL: bool> Drop for Sink<'_, D, LOCAL> {
    fn drop(&mut self) {
        self.rollback(self.partial);
    }
}

impl<D: BlockingStreamSink> BlockingStreamSink for Sink<'_, D, false> {
    type Error = ArchiveError;
    fn write_chunk(&mut self, input: &[u8]) -> Result<usize, ArchiveError> {
        self.begin(input)?;
        let accepted = self
            .inner
            .write_chunk(input)
            .map_err(|_| ArchiveError::Sink)?;
        self.record(input, accepted)
    }
    fn commit(&mut self) -> Result<(), ArchiveError> {
        self.verify()?;
        self.inner.commit().map_err(|_| ArchiveError::Sink)?;
        self.finish();
        Ok(())
    }
    fn abort(&mut self, partial: StreamPartialState) {
        self.rollback(partial);
    }
}

impl<D: AsyncStreamSink + Send> AsyncStreamSink for Sink<'_, D, false> {
    type Error = ArchiveError;
    async fn write_chunk<'a>(&'a mut self, input: &'a [u8]) -> Result<usize, ArchiveError> {
        self.begin(input)?;
        let accepted = self
            .inner
            .write_chunk(input)
            .await
            .map_err(|_| ArchiveError::Sink)?;
        self.record(input, accepted)
    }
    async fn commit(&mut self) -> Result<(), ArchiveError> {
        self.verify()?;
        self.inner.commit().await.map_err(|_| ArchiveError::Sink)?;
        self.finish();
        Ok(())
    }
    fn abort(&mut self, partial: StreamPartialState) {
        self.rollback(partial);
    }
}

impl<D: LocalAsyncStreamSink> LocalAsyncStreamSink for Sink<'_, D, true> {
    type Error = ArchiveError;
    async fn write_chunk_local<'a>(&'a mut self, input: &'a [u8]) -> Result<usize, ArchiveError> {
        self.begin(input)?;
        let accepted = self
            .inner
            .write_chunk_local(input)
            .await
            .map_err(|_| ArchiveError::Sink)?;
        self.record(input, accepted)
    }
    async fn commit_local(&mut self) -> Result<(), ArchiveError> {
        self.verify()?;
        self.inner
            .commit_local()
            .await
            .map_err(|_| ArchiveError::Sink)?;
        self.finish();
        Ok(())
    }
    fn abort_local(&mut self, partial: StreamPartialState) {
        self.rollback(partial);
    }
}
