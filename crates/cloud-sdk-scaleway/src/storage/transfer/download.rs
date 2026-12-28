use super::*;
use crate::storage::object::Downloaded;
use cloud_sdk::transport::{
    AsyncStreamSink, AsyncStreamSource, BlockingStreamSink, BlockingStreamSource,
    LocalAsyncStreamSink, StreamCompletion, StreamOutcome, StreamRead, StreamReplayability,
    drive_async_stream, drive_blocking_stream, drive_local_stream,
};
use cloud_sdk_sanitization::SecretBuffer;

struct Source<'a>(&'a [u8]);

impl BlockingStreamSource for Source<'_> {
    type Error = Error;
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    fn read_chunk(&mut self, out: &mut [u8]) -> Result<StreamRead> {
        if self.0.is_empty() {
            return Ok(StreamRead::End);
        }
        if out.is_empty() {
            return Err(Error::Limit);
        }
        let (part, rest) = self.0.split_at(self.0.len().min(out.len()));
        out.get_mut(..part.len())
            .ok_or(Error::Limit)?
            .copy_from_slice(part);
        self.0 = rest;
        Ok(StreamRead::Chunk(part.len()))
    }
}

impl AsyncStreamSource for Source<'_> {
    type Error = Error;
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    async fn read_chunk(&mut self, out: &mut [u8]) -> Result<StreamRead> {
        BlockingStreamSource::read_chunk(self, out)
    }
}

impl Downloaded {
    fn verified(&self, expected: &Checksum, chunk: usize) -> Result<(StreamPolicy, Source<'_>)> {
        if self.bytes().len() > cloud_sdk::transport::MAX_RAW_RESPONSE_BODY_BYTES
            || chunk > MAX_STREAM_CHUNK_BYTES
        {
            return Err(Error::Limit);
        }
        let length = u64::try_from(self.bytes().len()).map_err(|_| Error::Limit)?;
        if self.metadata.length != length || &Checksum::of(self.bytes()) != expected {
            return Err(Error::Integrity);
        }
        Ok((
            policy(length, StreamKind::FiniteDownload, chunk)?,
            Source(self.bytes()),
        ))
    }

    /// Commit already checked bytes to a transactional sink only if the
    /// caller's independent checksum matches. On failure discard tentative data.
    pub fn commit_blocking(
        self,
        expected: &Checksum,
        sink: &mut impl BlockingStreamSink,
        scratch: &mut [u8],
    ) -> Result<StreamCompletion> {
        let mut guard = SecretBuffer::new(scratch);
        let (policy, mut source) = self.verified(expected, guard.as_slice().len())?;
        drive_blocking_stream(
            policy,
            &mut source,
            sink,
            guard.as_mut_slice(),
            &mut StreamOutcome::new(),
        )
        .map_err(|_| Error::Integrity)
    }

    /// Transactional Send-async commit with the same digest check.
    pub fn commit_async(
        self,
        expected: &Checksum,
        sink: &mut (impl AsyncStreamSink + Send),
        scratch: &mut [u8],
    ) -> impl core::future::Future<Output = Result<StreamCompletion>> + Send {
        let mut guard = SecretBuffer::new(scratch);
        async move {
            let (policy, mut source) = self.verified(expected, guard.as_slice().len())?;
            drive_async_stream(
                policy,
                &mut source,
                sink,
                guard.as_mut_slice(),
                &mut StreamOutcome::new(),
            )
            .await
            .map_err(|_| Error::Integrity)
        }
    }

    /// Transactional local-async commit.
    pub fn commit_local_async(
        self,
        expected: &Checksum,
        sink: &mut impl LocalAsyncStreamSink,
        scratch: &mut [u8],
    ) -> impl core::future::Future<Output = Result<StreamCompletion>> {
        let mut guard = SecretBuffer::new(scratch);
        async move {
            let (policy, mut source) = self.verified(expected, guard.as_slice().len())?;
            drive_local_stream(
                policy,
                &mut source,
                sink,
                guard.as_mut_slice(),
                &mut StreamOutcome::new(),
            )
            .await
            .map_err(|_| Error::Integrity)
        }
    }
}
