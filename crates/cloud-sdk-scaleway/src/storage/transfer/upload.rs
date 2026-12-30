use super::complete::Complete;
use super::*;
use crate::{
    credentials::{AccessKeyPair, CredentialSnapshot},
    signing::StreamingVariant,
    storage::{Reply, Scratch},
    transfer::{DataError, DataTransfer, TransferAuth, TransferFailure, UploadFailure},
};
use cloud_sdk::{
    authentication::{CredentialTimestamp, UnixTime},
    transport::{
        AsyncTransferExecutor, BlockingTransferExecutor, DeliveryPhase, LocalTransferExecutor,
    },
};
use cloud_sdk_sanitization::SecretBuffer;

/// Caller-owned time sources sampled synchronously at dispatch. PermitClock
/// supplies Unix seconds, while the credential lifetime uses a monotonic
/// timestamp from the same observation. Neither source may move backwards.
pub trait StorageClock: cloud_sdk::operation::PermitClock + Sync {
    /// Current timestamp in the admitted credential's monotonic clock domain.
    fn credential_time(&self) -> CredentialTimestamp;
}

/// An independently scoped C7 generation and live caller-owned clocks.
#[derive(Clone, Copy)]
pub struct SigningSnapshot<'a> {
    /// Scoped key pair, never a raw authorization field.
    pub credentials: &'a CredentialSnapshot<'a, AccessKeyPair>,
    /// Never capture a stale time at async future construction.
    pub clock: &'a dyn StorageClock,
}

/// Explicit signing profile for a positive-length PUT or upload part.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UploadEncoding {
    /// Sign a SHA-256 digest and stream the exact unencoded request bytes.
    Identity,
    /// Explicit aws-chunked profile, never an automatic retry.
    Chunked {
        /// Signed chunks or signed SHA-256 trailer.
        variant: StreamingVariant,
        /// Decoded bytes per signed frame, 8192..=16777216.
        chunk_size: usize,
    },
}

/// Finite producer inputs. The payload cannot be replaced after review.
pub struct UploadStream<'a> {
    /// Trusted C7 snapshot and caller clocks.
    pub access: SigningSnapshot<'a>,
    /// Explicit transfer profile.
    pub encoding: UploadEncoding,
    /// Reusable scratch for encoded bytes; cleared even on cancellation.
    pub scratch: &'a mut [u8],
}

impl UploadEncoding {
    fn limits(self, length: usize, scratch: usize) -> Result<StreamPolicy> {
        let decoded = u64::try_from(length).map_err(|_| Error::Limit)?;
        if decoded == 0 || scratch == 0 || scratch > MAX_STREAM_CHUNK_BYTES {
            return Err(Error::Limit);
        }
        let ceiling = match self {
            Self::Identity => decoded,
            Self::Chunked { chunk_size, .. } => {
                if !(8192..=MAX_STREAM_CHUNK_BYTES).contains(&chunk_size) {
                    return Err(Error::Limit);
                }
                // Reserve at most 128 bytes per frame plus terminal and trailers.
                // C9 computes the exact encoded length. C10 checks and binds it.
                let frames =
                    u64::try_from(length.div_ceil(chunk_size)).map_err(|_| Error::Limit)?;
                decoded
                    .saturating_add(frames.saturating_mul(128))
                    .saturating_add(512)
            }
        };
        if u64::try_from(scratch)
            .map_err(|_| Error::Limit)?
            .saturating_mul(u64::from(MAX_STREAM_CHUNKS))
            < ceiling
        {
            return Err(Error::Limit);
        }
        let limits = StreamLimits::new(
            ceiling,
            scratch,
            MAX_STREAM_CHUNKS,
            MAX_STREAM_OBSERVATIONS,
            8,
        )
        .map_err(|_| Error::Limit)?;
        StreamPolicy::new(
            StreamKind::FiniteUpload,
            StreamFraming::Declared(decoded),
            StreamSinkMode::Direct,
            limits,
        )
        .map_err(|_| Error::Limit)
    }

    fn auth(self, access: SigningSnapshot<'_>, now: UnixTime) -> TransferAuth<'_> {
        match self {
            Self::Identity => TransferAuth::sigv4(access.credentials, now),
            Self::Chunked {
                variant,
                chunk_size,
            } => TransferAuth::sigv4_stream(access.credentials, now, variant, chunk_size),
        }
    }
}

fn admission(error: DataError) -> Error {
    match error {
        DataError::Endpoint(_) | DataError::Operation => Error::Scope,
        DataError::Credential(_) | DataError::Signing(_) | DataError::Family => Error::Signing,
        DataError::Stream => Error::Limit,
        _ => Error::Input,
    }
}

fn classify(failure: UploadFailure<()>) -> Error {
    if let Some(status) = failure.observed_status()
        && !status.is_success()
    {
        return super::super::xml::failure(status.get(), &[]).unwrap_or(Error::Response);
    }
    let delivery = Error::transport(failure.phase(), failure.observed_status());
    match failure.into_error() {
        TransferFailure::Admission(e) => admission(e),
        TransferFailure::Response(_) => Error::Response,
        TransferFailure::Execution(_) => delivery,
    }
}

macro_rules! upload {
    ($this:ident, $exec:ident, $access:ident, $encoding:ident, $buf:ident,
     $guard:ident, $send:ident $(, $await:ident)?) => {{
        let operation = &$this.0;
        if !matches!(operation.action(), Action::PutObject | Action::UploadPart)
            || operation.header("content-encoding").is_some()
        {
            return Err(Error::Unsupported);
        }
        let response = $buf?;
        let mut bytes = $guard;
        let data = &operation.data;
        let encoding = $encoding;
        let access = $access;
        let limits = encoding.limits(data.payload.len(), bytes.as_slice().len())?;
        let mut headers = data.entries()?;
        // Never change a multipart upload's declared checksum profile. The
        // trailer replaces the header on the wire, not its required echo.
        if let UploadEncoding::Chunked {
            variant: StreamingVariant::SignedSha256Trailer, ..
        } = encoding {
            if operation.header("x-amz-checksum-sha256").is_none() {
                return Err(Error::Unsupported);
            }
            headers.retain(|h| !h.name().eq_ignore_ascii_case("x-amz-checksum-sha256"));
        }
        let errors = xml_media()?;
        let prepared = data.snapshot(&headers, &errors)?;
        let raw = prepared.raw_response_policy();
        let bound = data.client.destination.bind(prepared.transport_request().target())
            .map_err(|_| Error::Scope)?;
        let mut profile = Build::new(192);
        write!(profile, "producer:sha256:{encoding:?}:{}", data.payload.len())?;
        let checksum = Checksum::of(data.payload);
        let plan = data.snapshot_body(&headers, &errors, checksum.bytes())?;
        let mut digest = [0; 32];
        let binding = $this.context(profile.0.as_str())?;
        let fingerprint = $this.fingerprint(plan, &mut digest, &binding)?;
        let mut permit = CostPermit::new(fingerprint.subject(), access.clock.now())
            .map_err(|_| Error::Consent)?;
        let clock = access.clock.now();
        let observed = access.clock.credential_time();
        let auth = encoding.auth(access, UnixTime::from_seconds(clock.as_seconds()));
        let call = DataTransfer::new(bound, prepared, limits, auth).map_err(admission)?;
        let attempt = permit.begin(clock).map_err(|_| Error::Consent)?;
        let executor = Complete($exec);
        let outcome = call.$send(&executor, observed, bytes.as_mut_slice(), response)$(.$await)?;
        match outcome {
            Ok(checked) => {
                let result = operation.finish_checked(raw, checked);
                if result.is_ok() {
                    attempt.complete_applied();
                } else {
                    attempt.complete(DeliveryPhase::ResponseStarted);
                }
                result
            }
            Err(failure) => {
                attempt.complete(failure.phase());
                Err(classify(failure))
            }
        }
    }};
}

impl<T> Approved<'_, T> {
    /// Stream one nonempty approved PUT or upload part via the C10 handoff.
    /// Empty objects use ordinary buffered execution.
    pub fn upload_blocking(
        self,
        executor: &impl BlockingTransferExecutor,
        spec: UploadStream<'_>,
        scratch: Scratch<'_>,
    ) -> Result<Reply<T>> {
        let UploadStream {
            access,
            encoding,
            scratch: bytes,
        } = spec;
        let response = scratch.open(self.0.response_capacity());
        let guard = SecretBuffer::new(bytes);
        upload!(
            self,
            executor,
            access,
            encoding,
            response,
            guard,
            upload_body_blocking
        )
    }

    /// Send-async C10 producer with credential reservation across I/O.
    pub fn upload_async(
        self,
        executor: &impl AsyncTransferExecutor,
        spec: UploadStream<'_>,
        scratch: Scratch<'_>,
    ) -> impl core::future::Future<Output = Result<Reply<T>>> + Send
    where
        T: Send + Sync,
    {
        let UploadStream {
            access,
            encoding,
            scratch: bytes,
        } = spec;
        let response = scratch.open(self.0.response_capacity());
        let guard = SecretBuffer::new(bytes);
        async move {
            upload!(
                self,
                executor,
                access,
                encoding,
                response,
                guard,
                upload_body_async,
                await
            )
        }
    }

    /// Local C10 producer, including non-Send single-threaded transports.
    pub fn upload_local_async(
        self,
        executor: &impl LocalTransferExecutor,
        spec: UploadStream<'_>,
        scratch: Scratch<'_>,
    ) -> impl core::future::Future<Output = Result<Reply<T>>> {
        let UploadStream {
            access,
            encoding,
            scratch: bytes,
        } = spec;
        let response = scratch.open(self.0.response_capacity());
        let guard = SecretBuffer::new(bytes);
        async move {
            upload!(
                self,
                executor,
                access,
                encoding,
                response,
                guard,
                upload_body_local,
                await
            )
        }
    }
}
