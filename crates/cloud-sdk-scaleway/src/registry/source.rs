use cloud_sdk::transport::{
    AsyncStreamSource, BlockingStreamSource, LocalAsyncStreamSource, StreamRead,
    StreamReplayability,
};
use sha2::{Digest as _, Sha256};

use super::{Digest, Error, upload::Progress};

// An adapter cannot classify a failed provider source more precisely than
// "upload failed". Retain a payload-free reason across the neutral boundary.
pub(super) struct Check {
    pub hash: Sha256,
    remaining: u64,
    expected: Option<Digest>,
    pub failure: Option<Error>,
    pub complete: bool,
}

impl Check {
    pub fn new(progress: &mut Progress, length: u64) -> Self {
        Self {
            hash: core::mem::take(&mut progress.hash),
            remaining: length,
            expected: progress.final_digest(),
            failure: None,
            complete: false,
        }
    }

    fn observe<E>(
        &mut self,
        result: Result<StreamRead, E>,
        bytes: &[u8],
    ) -> Result<StreamRead, Error> {
        let read = self.validate(result, bytes);
        if let Err(error) = read {
            self.failure = Some(error);
        }
        read
    }

    fn validate<E>(
        &mut self,
        result: Result<StreamRead, E>,
        bytes: &[u8],
    ) -> Result<StreamRead, Error> {
        if self.failure.is_some() || self.complete {
            return Err(Error::Source);
        }
        let read = result.map_err(|_| Error::Source)?;
        match read {
            StreamRead::Chunk(n) => {
                let prefix = bytes.get(..n).ok_or(Error::Source)?;
                let n = u64::try_from(n).map_err(|_| Error::Limit)?;
                self.remaining = self.remaining.checked_sub(n).ok_or(Error::Size)?;
                self.hash.update(prefix);
                // Withhold the final chunk itself on mismatch. The executor
                // also withholds it from the peer until a verified EOF.
                if self.remaining == 0
                    && let Some(expected) = self.expected
                {
                    Digest::finish(self.hash.clone()).check(Some(expected))?;
                }
            }
            StreamRead::End if self.remaining != 0 => return Err(Error::Size),
            StreamRead::End => self.complete = true,
            StreamRead::Wait => {}
        }
        Ok(read)
    }
}

pub(super) struct Checked<'a, S, const LOCAL: bool>(pub &'a mut S, pub &'a mut Check);

impl<S: BlockingStreamSource> BlockingStreamSource for Checked<'_, S, false> {
    type Error = Error;

    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }

    fn read_chunk(&mut self, output: &mut [u8]) -> Result<StreamRead, Error> {
        let result = self.0.read_chunk(output);
        self.1.observe(result, output)
    }
}

impl<S: AsyncStreamSource + Send> AsyncStreamSource for Checked<'_, S, false> {
    type Error = Error;

    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }

    async fn read_chunk<'a>(&'a mut self, output: &'a mut [u8]) -> Result<StreamRead, Error> {
        let result = self.0.read_chunk(output).await;
        self.1.observe(result, output)
    }
}

impl<S: LocalAsyncStreamSource> LocalAsyncStreamSource for Checked<'_, S, true> {
    type Error = Error;

    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }

    async fn read_chunk_local<'a>(&'a mut self, output: &'a mut [u8]) -> Result<StreamRead, Error> {
        let result = self.0.read_chunk_local(output).await;
        self.1.observe(result, output)
    }
}
