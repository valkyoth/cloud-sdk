use cloud_sdk::{
    authentication::UnixTime,
    operation::PreparedRequest,
    transport::{
        AsyncStreamSource, BlockingStreamSource, EndpointIdentity, StreamRead, StreamReplayability,
    },
};
use core::fmt;
use sha2::{Digest, Sha256};

use super::{
    Binding, Mode, SignedRequest, SigningCredentials, SigningError, WireHead, canonical::Chain,
    compose, crypto,
};

mod frame;
mod plan;

use frame::Frame;
pub(super) use plan::Plan;
pub use plan::StreamingVariant;

/// Signs an immutable S3 PUT body for one incremental aws-chunked dispatch.
///
/// This is explicit protocol compatibility, not evidence that a particular
/// Scaleway deployment accepts trailers. Never retry by changing mode.
/// `chunk_size` is the decoded data size (8 KiB through 16 MiB); only the
/// final data chunk may be smaller. Transport reads may be arbitrarily short.
pub fn sign_stream<'a>(
    prepared: PreparedRequest<'a>,
    credentials: &SigningCredentials<'_>,
    now: UnixTime,
    variant: StreamingVariant,
    chunk_size: usize,
) -> Result<SignedStream<'a>, SigningError> {
    let domain = Binding::validate(prepared, credentials)?;
    build(prepared, domain, credentials, now, variant, chunk_size)
}

pub(super) fn build<'a>(
    prepared: PreparedRequest<'a>,
    domain: Binding<'a>,
    credentials: &SigningCredentials<'_>,
    now: UnixTime,
    variant: StreamingVariant,
    chunk_size: usize,
) -> Result<SignedStream<'a>, SigningError> {
    let plan = Plan::new(
        prepared.transport_request().body().len(),
        chunk_size,
        variant,
    )?;
    let (signed, chain) = compose(prepared, domain, credentials, now, Mode::Streaming(plan))?;
    Ok(SignedStream {
        signed,
        plan,
        chain: Some(chain),
    })
}

/// Seed signature plus a one-shot chain bound to the exact prepared body.
pub struct SignedStream<'a> {
    signed: SignedRequest<'a>,
    plan: Plan,
    chain: Option<Chain>,
}

impl<'a> SignedStream<'a> {
    /// Returns the original prepared operation, including the decoded body.
    #[must_use]
    pub const fn prepared(&self) -> PreparedRequest<'a> {
        self.signed.prepared()
    }

    /// Exact number of encoded bytes the stream will produce.
    #[must_use]
    pub const fn encoded_len(&self) -> u64 {
        self.plan.encoded
    }

    /// Exclusive deadline for starting dispatch.
    #[must_use]
    pub const fn expires_at(&self) -> UnixTime {
        self.signed.expires_at()
    }

    /// Opens a single, non-replayable dispatch after destination and time checks.
    pub fn open(
        &mut self,
        endpoint: EndpointIdentity<'_>,
        now: UnixTime,
    ) -> Result<(WireHead<'_>, SignedBody<'_>), SigningError> {
        let head = self.signed.head(endpoint, now)?;
        let chain = self.chain.take().ok_or(SigningError::Aborted)?;
        let body = SignedBody {
            chain: Some(chain),
            timestamp: self.signed.window.timestamp(),
            pending: self.signed.prepared.transport_request().body(),
            remaining: self.plan.encoded,
            chunk_size: self.plan.chunk_size,
            checksum: (self.plan.variant == StreamingVariant::SignedSha256Trailer)
                .then(Sha256::new),
            frame: None,
            aborted: false,
        };
        Ok((head, body))
    }
}

impl fmt::Debug for SignedStream<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SignedStream([redacted])")
    }
}

/// Incremental encoder for the neutral blocking, Send-async and local stream drivers.
///
/// The caller owns cleanup of output scratch. Drop on cancellation. End is
/// emitted only after the signed terminal frame has been completely read.
pub struct SignedBody<'a> {
    chain: Option<Chain>,
    timestamp: &'a str,
    pending: &'a [u8],
    remaining: u64,
    chunk_size: usize,
    checksum: Option<Sha256>,
    frame: Option<Frame<'a>>,
    aborted: bool,
}

impl SignedBody<'_> {
    fn read(&mut self, output: &mut [u8]) -> Result<StreamRead, SigningError> {
        if self.aborted {
            return Err(SigningError::Aborted);
        }
        let result = self.read_frame(output);
        if result.is_err() {
            self.aborted = true;
            self.chain = None;
            self.frame = None;
            self.checksum = None;
        }
        result
    }

    fn read_frame(&mut self, output: &mut [u8]) -> Result<StreamRead, SigningError> {
        if self.frame.is_none() && self.chain.is_none() {
            return if self.remaining == 0 {
                Ok(StreamRead::End)
            } else {
                Err(SigningError::Encoding)
            };
        }
        if output.is_empty() {
            return Err(SigningError::Limit);
        }
        if self.frame.is_none() {
            let chain = self.chain.as_mut().ok_or(SigningError::Aborted)?;
            let (data, rest) = self
                .pending
                .split_at(self.pending.len().min(self.chunk_size));
            self.pending = rest;
            let trailer = if data.is_empty() {
                self.checksum
                    .take()
                    .map(|hash| crypto::digest(hash, true))
                    .transpose()?
            } else {
                if let Some(hash) = &mut self.checksum {
                    hash.update(data);
                }
                None
            };
            self.frame = Some(Frame::new(
                chain,
                self.timestamp,
                data,
                trailer.as_ref().map(super::Text::as_str),
            )?);
            if data.is_empty() {
                self.chain = None;
            }
        }
        let frame = self.frame.as_mut().ok_or(SigningError::Aborted)?;
        let (count, done) = frame.copy(output)?;
        if done {
            self.frame = None;
        }
        self.remaining = self
            .remaining
            .checked_sub(u64::try_from(count).map_err(|_| SigningError::Limit)?)
            .ok_or(SigningError::Encoding)?;
        Ok(StreamRead::Chunk(count))
    }
}

impl fmt::Debug for SignedBody<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SignedBody([redacted])")
    }
}

impl BlockingStreamSource for SignedBody<'_> {
    type Error = SigningError;

    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }

    fn read_chunk(&mut self, output: &mut [u8]) -> Result<StreamRead, Self::Error> {
        self.read(output)
    }
}

impl AsyncStreamSource for SignedBody<'_> {
    type Error = SigningError;

    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }

    async fn read_chunk(&mut self, output: &mut [u8]) -> Result<StreamRead, Self::Error> {
        self.read(output)
    }
}
