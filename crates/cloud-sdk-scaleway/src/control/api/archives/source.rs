use super::ArchiveError;
use cloud_sdk::transport::{
    AsyncStreamSource, BlockingStreamSource, LocalAsyncStreamSource, StreamRead,
    StreamReplayability,
};
use sha2::{Digest, Sha256};

pub(super) fn digest(hash: Sha256, expected: &[u8; 32]) -> Result<(), ArchiveError> {
    let mut actual = hash.finalize();
    let matches = actual.as_slice() == expected;
    cloud_sdk_sanitization::sanitize_bytes(actual.as_mut_slice());
    matches.then_some(()).ok_or(ArchiveError::Digest)
}

/// Non-replayable adapter. Do not release the last chunk on digest mismatch.
pub(super) struct Source<'a, S, const LOCAL: bool> {
    source: &'a mut S,
    remaining: u64,
    expected: &'a [u8; 32],
    hash: Option<Sha256>,
    pub(super) failure: Option<ArchiveError>,
    pub(super) complete: bool,
}

impl<'a, S, const LOCAL: bool> Source<'a, S, LOCAL> {
    pub(super) fn new(source: &'a mut S, size: u64, expected: &'a [u8; 32]) -> Self {
        Self {
            source,
            remaining: size,
            expected,
            hash: Some(Sha256::new()),
            failure: None,
            complete: false,
        }
    }

    fn observe<E>(
        &mut self,
        read: Result<StreamRead, E>,
        bytes: &[u8],
    ) -> Result<StreamRead, ArchiveError> {
        let checked = read.map_err(|_| ArchiveError::Source).and_then(|event| {
            if self.complete || self.failure.is_some() {
                return Err(ArchiveError::Source);
            }
            match event {
                StreamRead::Chunk(n) => {
                    let chunk = bytes.get(..n).ok_or(ArchiveError::Source)?;
                    let length = u64::try_from(n).map_err(|_| ArchiveError::Limit)?;
                    self.remaining = self
                        .remaining
                        .checked_sub(length)
                        .ok_or(ArchiveError::Source)?;
                    let hash = self.hash.as_mut().ok_or(ArchiveError::Source)?;
                    hash.update(chunk);
                    if self.remaining == 0 {
                        digest(self.hash.take().ok_or(ArchiveError::Source)?, self.expected)?;
                    }
                }
                StreamRead::Wait => {}
                StreamRead::End if self.hash.is_some() => return Err(ArchiveError::Source),
                StreamRead::End => self.complete = true,
            }
            Ok(event)
        });
        if let Err(error) = checked {
            self.failure.get_or_insert(error);
        }
        checked
    }
}

impl<S: BlockingStreamSource> BlockingStreamSource for Source<'_, S, false> {
    type Error = ArchiveError;
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    fn read_chunk(&mut self, output: &mut [u8]) -> Result<StreamRead, ArchiveError> {
        let read = self.source.read_chunk(output);
        self.observe(read, output)
    }
}

impl<S: AsyncStreamSource + Send> AsyncStreamSource for Source<'_, S, false> {
    type Error = ArchiveError;
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    async fn read_chunk<'a>(
        &'a mut self,
        output: &'a mut [u8],
    ) -> Result<StreamRead, ArchiveError> {
        let read = self.source.read_chunk(output).await;
        self.observe(read, output)
    }
}

impl<S: LocalAsyncStreamSource> LocalAsyncStreamSource for Source<'_, S, true> {
    type Error = ArchiveError;
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    async fn read_chunk_local<'a>(
        &'a mut self,
        output: &'a mut [u8],
    ) -> Result<StreamRead, ArchiveError> {
        let read = self.source.read_chunk_local(output).await;
        self.observe(read, output)
    }
}
