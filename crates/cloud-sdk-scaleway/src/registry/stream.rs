use core::fmt;

use cloud_sdk::{
    Method,
    transport::{
        AsyncStreamSink, BlockingStreamSink, BoundTransport, LocalAsyncStreamSink, RequestTarget,
        StreamFraming, StreamKind, StreamLimits, StreamPartialState, StreamPolicy, StreamSinkMode,
        TransportRequest,
    },
};
use sha2::{Digest as _, Sha256};

use super::{Blob, Digest, Error, Repository, target::Target};

/// Exact GET and transactional policy for large blob downloads. A neutral
/// transfer adapter owns HTTP framing, deadlines, cancellation and staging.
/// The repository and content identity cannot be replaced by a response link.
pub struct Download<'a> {
    repo: Repository<'a>,
    target: Target,
    expected: Blob,
    policy: StreamPolicy,
}

impl<'a> Download<'a> {
    /// Selects one content-addressed blob within explicit progress limits.
    pub fn new(repo: Repository<'a>, expected: Blob, limits: StreamLimits) -> Result<Self, Error> {
        let target = Target::build(format_args!(
            "/v2/{}/blobs/{}",
            repo.name(),
            expected.digest
        ))?;
        let policy = StreamPolicy::new(
            StreamKind::FiniteDownload,
            StreamFraming::Declared(expected.size),
            StreamSinkMode::Transactional,
            limits,
        )
        .map_err(|_| Error::Limit)?;
        Ok(Self {
            repo,
            target,
            expected,
            policy,
        })
    }

    /// The caller-selected repository and bound destination.
    #[must_use]
    pub const fn repository(&self) -> Repository<'a> {
        self.repo
    }

    /// The exact transactional stream policy for the neutral executor.
    #[must_use]
    pub const fn policy(&self) -> StreamPolicy {
        self.policy
    }

    pub(super) fn request(
        &self,
        transport: &(impl BoundTransport + ?Sized),
    ) -> Result<TransportRequest<'_>, Error> {
        let target = RequestTarget::new(self.target.as_str()).map_err(|_| Error::Binding)?;
        let bound = self
            .repo
            .destination()
            .bind(target)
            .map_err(|_| Error::Binding)?;
        self.repo
            .destination()
            .verify_transport(transport)
            .map_err(|_| Error::Binding)?;
        Ok(TransportRequest::new(Method::Get, bound.target()))
    }

    /// Wraps a transactional blocking or Send-async sink. The neutral driver
    /// must abort on cancellation and any failure, including commit failure.
    pub fn sink<'s, D>(&self, sink: &'s mut D) -> VerifiedSink<'s, D> {
        VerifiedSink {
            sink,
            expected: self.expected,
            hash: Some(Sha256::new()),
            bytes: 0,
            terminal: false,
        }
    }

    /// Equivalent adapter for a local-only, potentially non-Send sink.
    pub fn local_sink<'s, D>(&self, sink: &'s mut D) -> LocalVerifiedSink<'s, D> {
        LocalVerifiedSink(self.sink(sink))
    }
}

/// A sink error that does not format the underlying error or any payload.
#[derive(Eq, PartialEq)]
pub enum SinkError<E> {
    /// Size, digest or lifecycle verification failed.
    Verification(Error),
    /// The underlying sink rejected the write or commit.
    Sink(E),
}

impl<E> fmt::Debug for SinkError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Verification(e) => e.fmt(f),
            Self::Sink(_) => f.write_str("Sink([redacted])"),
        }
    }
}

impl<E> fmt::Display for SinkError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Verification(e) => e.fmt(f),
            Self::Sink(_) => f.write_str("registry transactional sink failed"),
        }
    }
}

impl<E> core::error::Error for SinkError<E> {}

/// Incrementally hashes only the prefix actually accepted by the sink.
/// The underlying sink must keep all tentative output hidden until commit.
pub struct VerifiedSink<'s, D> {
    sink: &'s mut D,
    expected: Blob,
    hash: Option<Sha256>,
    bytes: u64,
    terminal: bool,
}

/// Local-only version of [`VerifiedSink`].
pub struct LocalVerifiedSink<'s, D>(VerifiedSink<'s, D>);

impl<D> VerifiedSink<'_, D> {
    fn check(&self, input: &[u8]) -> Result<(), Error> {
        let len = u64::try_from(input.len()).map_err(|_| Error::Limit)?;
        if self.hash.is_none() || len > self.expected.size.saturating_sub(self.bytes) {
            return Err(Error::Size);
        }
        Ok(())
    }

    fn record(&mut self, input: &[u8], accepted: usize) -> Result<usize, Error> {
        let bytes = input.get(..accepted).ok_or(Error::Size)?;
        let len = u64::try_from(accepted).map_err(|_| Error::Limit)?;
        self.bytes = self.bytes.checked_add(len).ok_or(Error::Limit)?;
        self.hash.as_mut().ok_or(Error::Policy)?.update(bytes);
        Ok(accepted)
    }

    fn verify(&mut self) -> Result<(), Error> {
        let hash = self.hash.take().ok_or(Error::Policy)?;
        if self.bytes != self.expected.size {
            return Err(Error::Size);
        }
        Digest::finish(hash).check(Some(self.expected.digest))
    }

    fn abort_once(&mut self) -> bool {
        self.hash = None;
        !core::mem::replace(&mut self.terminal, true)
    }
}

impl<D: BlockingStreamSink> BlockingStreamSink for VerifiedSink<'_, D> {
    type Error = SinkError<D::Error>;

    fn write_chunk(&mut self, input: &[u8]) -> Result<usize, Self::Error> {
        self.check(input).map_err(SinkError::Verification)?;
        let accepted = self.sink.write_chunk(input).map_err(SinkError::Sink)?;
        self.record(input, accepted)
            .map_err(SinkError::Verification)
    }

    fn commit(&mut self) -> Result<(), Self::Error> {
        self.verify().map_err(SinkError::Verification)?;
        self.sink.commit().map_err(SinkError::Sink)?;
        self.terminal = true;
        Ok(())
    }

    fn abort(&mut self, partial: StreamPartialState) {
        if self.abort_once() {
            self.sink.abort(partial);
        }
    }
}

impl<D: AsyncStreamSink + Send> AsyncStreamSink for VerifiedSink<'_, D> {
    type Error = SinkError<D::Error>;

    async fn write_chunk<'op>(&'op mut self, input: &'op [u8]) -> Result<usize, Self::Error> {
        self.check(input).map_err(SinkError::Verification)?;
        let accepted = self
            .sink
            .write_chunk(input)
            .await
            .map_err(SinkError::Sink)?;
        self.record(input, accepted)
            .map_err(SinkError::Verification)
    }

    async fn commit(&mut self) -> Result<(), Self::Error> {
        self.verify().map_err(SinkError::Verification)?;
        self.sink.commit().await.map_err(SinkError::Sink)?;
        self.terminal = true;
        Ok(())
    }

    fn abort(&mut self, partial: StreamPartialState) {
        if self.abort_once() {
            self.sink.abort(partial);
        }
    }
}

impl<D: LocalAsyncStreamSink> LocalAsyncStreamSink for LocalVerifiedSink<'_, D> {
    type Error = SinkError<D::Error>;

    async fn write_chunk_local<'op>(&'op mut self, input: &'op [u8]) -> Result<usize, Self::Error> {
        self.0.check(input).map_err(SinkError::Verification)?;
        let accepted = self
            .0
            .sink
            .write_chunk_local(input)
            .await
            .map_err(SinkError::Sink)?;
        self.0
            .record(input, accepted)
            .map_err(SinkError::Verification)
    }

    async fn commit_local(&mut self) -> Result<(), Self::Error> {
        self.0.verify().map_err(SinkError::Verification)?;
        self.0.sink.commit_local().await.map_err(SinkError::Sink)?;
        self.0.terminal = true;
        Ok(())
    }

    fn abort_local(&mut self, partial: StreamPartialState) {
        if self.0.abort_once() {
            self.0.sink.abort_local(partial);
        }
    }
}
