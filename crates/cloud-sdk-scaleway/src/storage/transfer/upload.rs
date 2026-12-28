use super::*;
use crate::{
    signing::{SignedBody, StreamingVariant},
    storage::{Reply, Scratch, execute::handoff, text::reserve},
};
use cloud_sdk::transport::{
    AsyncRawUploadExecutor, AsyncStreamSource, AuthorizedUpload, BlockingRawUploadExecutor,
    BlockingStreamSource, DeliveryPhase, LocalRawUploadExecutor, MAX_REQUEST_HEADERS, StreamRead,
    StreamReplayability,
};
use cloud_sdk_sanitization::SecretBuffer;

/// Explicit S3 aws-chunked mode. Never chosen as an automatic fallback.
pub struct UploadStream<'a> {
    /// Previously scoped credential.
    pub credentials: &'a SigningCredentials<'a>,
    /// UTC signature and approval check time.
    pub now: UnixTime,
    /// Signed chunks or signed SHA-256 trailer.
    pub variant: StreamingVariant,
    /// Decoded bytes per signed frame, 8192..=16777216.
    pub chunk_size: usize,
    /// Reusable encoded byte scratch for the raw executor.
    pub scratch: &'a mut [u8],
}

struct Tracked<'a> {
    body: SignedBody<'a>,
    eof: bool,
    remaining: u64,
}

impl Tracked<'_> {
    fn observe(&mut self, step: StreamRead) -> Result<StreamRead> {
        if self.eof {
            return Err(Error::Integrity);
        }
        match step {
            StreamRead::End if self.remaining == 0 => self.eof = true,
            StreamRead::Chunk(n) if n != 0 => {
                self.remaining = self
                    .remaining
                    .checked_sub(u64::try_from(n).map_err(|_| Error::Limit)?)
                    .ok_or(Error::Integrity)?;
            }
            _ => return Err(Error::Integrity),
        }
        Ok(step)
    }
}

impl BlockingStreamSource for Tracked<'_> {
    type Error = Error;
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    fn read_chunk(&mut self, out: &mut [u8]) -> Result<StreamRead> {
        let read =
            BlockingStreamSource::read_chunk(&mut self.body, out).map_err(|_| Error::Integrity)?;
        self.observe(read)
    }
}

impl AsyncStreamSource for Tracked<'_> {
    type Error = Error;
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    async fn read_chunk(&mut self, out: &mut [u8]) -> Result<StreamRead> {
        let read = AsyncStreamSource::read_chunk(&mut self.body, out)
            .await
            .map_err(|_| Error::Integrity)?;
        self.observe(read)
    }
}

macro_rules! upload {
    ($this:ident,$exec:ident,$spec:ident,$buf:ident,$guard:ident, |$wire:ident,$raw:ident,$upload:ident,$writer:ident| $send:expr) => {{
        let operation = &$this.0;
        if !matches!(operation.action(), Action::PutObject | Action::UploadPart) {
            return Err(Error::Unsupported);
        }
        let d = &operation.data;
        d.client
            .destination
            .verify_transport($exec)
            .map_err(|_| Error::Scope)?;
        let mut response = $buf;
        let $writer = response.writer();
        let mut guard = $guard;
        if $writer.body_capacity() < operation.response_capacity()
            || guard.as_slice().is_empty()
            || guard.as_slice().len() > MAX_STREAM_CHUNK_BYTES
        {
            return Err(Error::Limit);
        }
        let mut headers = d.entries()?;
        // C9 computes the exact same digest incrementally in the trailer.
        // The original request still requires verification of the response echo.
        if $spec.variant == StreamingVariant::SignedSha256Trailer {
            headers.retain(|h| !h.name().eq_ignore_ascii_case("x-amz-checksum-sha256"));
        }
        let errors = xml_media()?;
        let prepared = d.snapshot(&headers, &errors)?;
        let $raw = prepared.raw_response_policy();
        let mut signed = signing::sign_stream(
            prepared,
            $spec.credentials,
            $spec.now,
            $spec.variant,
            $spec.chunk_size,
        )
        .map_err(|_| Error::Signing)?;
        let encoded = signed.encoded_len();
        let (head, body) = signed
            .open(d.client.endpoint(), $spec.now)
            .map_err(|_| Error::Signing)?;
        let mut source = Tracked {
            body,
            eof: false,
            remaining: encoded,
        };
        let mut outgoing = reserve(MAX_REQUEST_HEADERS)?;
        let ($wire, authorization) = handoff(head, &[], Some(encoded), &mut outgoing)?;
        let mut context = Build::new(192);
        write!(
            context,
            "s3:aws-chunked:sha256:{:?}:{}:{}:{encoded}",
            $spec.variant,
            $spec.chunk_size,
            d.payload.len()
        )?;
        let checksum = Checksum::of(d.payload);
        let plan = d.snapshot_body(&headers, &errors, checksum.bytes())?;
        let mut digest = [0; 32];
        let fingerprint = $this.fingerprint(plan, &mut digest, context.0.as_str().as_bytes())?;
        let clock = PermitTimestamp::from_seconds($spec.now.as_seconds());
        let mut permit =
            CostPermit::new(fingerprint.subject(), clock).map_err(|_| Error::Consent)?;
        let $upload = AuthorizedUpload {
            expected: d.client.endpoint(),
            authorization,
            source: &mut source,
            policy: policy(encoded, StreamKind::FiniteUpload, guard.as_slice().len())?,
            scratch: guard.as_mut_slice(),
        };
        let attempt = permit.begin(clock).map_err(|_| Error::Consent)?;
        let result = $send.map_err(|_| Error::DeliveryUnknown).and_then(|()| {
            if !source.eof || source.remaining != 0 {
                return Err(Error::DeliveryUnknown);
            }
            operation.finish($raw, &response)
        });
        if result.is_ok() {
            attempt.complete_applied();
        } else {
            attempt.complete(DeliveryPhase::PossiblySent);
        }
        result
    }};
}

impl<T> Approved<'_, T> {
    /// One blocking upload. The original slice is not copied into plan scratch.
    pub fn upload_blocking(
        self,
        executor: &(impl BlockingRawUploadExecutor + ?Sized),
        spec: UploadStream<'_>,
        scratch: Scratch<'_>,
    ) -> Result<Reply<T>> {
        let response = scratch.open(self.0.response_capacity());
        let guard = SecretBuffer::new(spec.scratch);
        upload!(
            self,
            executor,
            spec,
            response,
            guard,
            |wire, raw, upload, writer| executor.upload(wire, raw, upload, writer)
        )
    }

    /// One cross-thread upload; cancellation never grants replay authority.
    pub fn upload_async(
        self,
        executor: &(impl AsyncRawUploadExecutor + ?Sized),
        spec: UploadStream<'_>,
        scratch: Scratch<'_>,
    ) -> impl core::future::Future<Output = Result<Reply<T>>> + Send
    where
        T: Send + Sync,
    {
        let response = scratch.open(self.0.response_capacity());
        let guard = SecretBuffer::new(spec.scratch);
        async move {
            upload!(
                self,
                executor,
                spec,
                response,
                guard,
                |wire, raw, upload, writer| executor.upload(wire, raw, upload, writer).await
            )
        }
    }

    /// Local-async equivalent for single-threaded executors.
    pub fn upload_local_async(
        self,
        executor: &(impl LocalRawUploadExecutor + ?Sized),
        spec: UploadStream<'_>,
        scratch: Scratch<'_>,
    ) -> impl core::future::Future<Output = Result<Reply<T>>> {
        let response = scratch.open(self.0.response_capacity());
        let guard = SecretBuffer::new(spec.scratch);
        async move {
            upload!(
                self,
                executor,
                spec,
                response,
                guard,
                |wire, raw, upload, writer| executor.upload_local(wire, raw, upload, writer).await
            )
        }
    }
}
