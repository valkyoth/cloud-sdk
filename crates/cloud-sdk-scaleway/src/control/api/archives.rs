//! Explicit handoff from checked Functions v1beta1 URL responses to one
//! separately bound Object Storage executor. No upload, download, deployment
//! or retry is implicit. This module never constructs or examines ZIP files.
//!
//! The presigned query is a bearer secret. Compare it to a separately
//! reviewed target, never log it and never use a returned URL as an origin.
//! Only the issuer and Object Storage have the key to validate the MAC.

use super::{
    Array, ContractError, ControlResponse, Entries, Item, Observed, Operation, Presence, Text,
    functions::v1beta1::api::{
        DownloadURL, GetFunctionDownloadURL, GetFunctionUploadURL, UploadURL,
    },
    intent::Subject,
};
use crate::{
    endpoint::{Audience, Destination, ReturnedUrl},
    identity::{Locality, ProjectId, Region, ResourceId},
};
use cloud_sdk::{
    Method,
    operation::{PermitClock, PermitValidity, PlanCost},
    transport::{
        BoundTransport, EndpointPolicyKind, PreparedTransfer, RequestHeader, RequestHeaders,
        RequestTarget, StreamFraming, StreamKind, StreamLimits, StreamPolicy, StreamSinkMode,
        TransferAuthorization, TransportFailure, TransportRequest,
    },
};
use cloud_sdk_sanitization::{SecretBoxBytes, SecretBuffer};
use core::fmt;

mod binding;
mod download;
#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
mod native;
mod query;
mod sink;
mod source;
mod upload;

pub(super) use binding::{Binding, binding};

const MAX_TARGET: usize = 2048;
const OCTET: &str = "application/octet-stream";

/// Maximum compressed bytes accepted by the Functions archive bridge.
pub const MAX_ARCHIVE_BYTES: u64 = 104_857_600;

/// Local review of transfer costs, separate from both control-plane approvals.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum ArchiveCost {
    /// The caller has independently established there is no charge for this transfer.
    VerifiedFree,
    /// The caller accepts this exact price and ceiling, including any egress.
    Billable(PlanCost),
}

/// Bounded failure classification; never carries a URL, source, sink or provider body.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ArchiveError {
    /// An independent function, origin, project, operation or exact target disagreed.
    Binding,
    /// Missing, malformed, duplicate or unsupported presigning parameter.
    Query,
    /// The requested headers cannot be reproduced by the supported wire profile.
    Headers,
    /// The review is outside the signature window or the dispatch clock is out of bounds.
    Validity,
    /// Invalid byte count, scratch space or stream limits.
    Limit,
    /// Protected storage could not be reserved.
    Allocation,
    /// The upload source failed, did not provide the promised bytes or did not finish.
    Source,
    /// The transactional sink failed to accept, verify or publish the download.
    Sink,
    /// The stream disagreed with its externally supplied SHA-256 digest.
    Digest,
    /// The trusted executor reported an error.
    Transport,
    /// The executor did not provide a complete, supported success response.
    Response,
}

impl fmt::Display for ArchiveError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "Scaleway function archive: {self:?}")
    }
}
impl core::error::Error for ArchiveError {}

/// The transport phase and observed HTTP status survive redaction.
pub type ArchiveFailure = TransportFailure<ArchiveError>;

/// Independent expectations for exactly one function, origin, target and byte count.
///
/// Keep the complete origin-form path and signed query in protected storage.
/// Do not construct the expectation from the response being checked.
#[must_use]
pub struct ArchiveReview<'a> {
    destination: Destination<'a>,
    function: ResourceId<'a>,
    target: SecretBoxBytes,
    bytes: u64,
    validity: PermitValidity,
    policy: StreamPolicy,
}

impl<'a> ArchiveReview<'a> {
    /// Check an independently approved target under an official bucket-scoped
    /// S3 destination. Its project and region must be those of the function.
    /// The target is copied into protected storage; caller copies remain caller-owned.
    /// The entire caller validity interval must fit inside the signed interval.
    pub fn new(
        destination: Destination<'a>,
        function: ResourceId<'a>,
        target: RequestTarget<'_>,
        bytes: u64,
        validity: PermitValidity,
        limits: StreamLimits,
    ) -> Result<Self, ArchiveError> {
        if destination.audience() != Audience::S3
            || destination.policy().kind() != EndpointPolicyKind::RegionDerived
            || destination.account().project().is_none()
        {
            return Err(ArchiveError::Binding);
        }
        let Locality::Regional(region) = destination.locality() else {
            return Err(ArchiveError::Binding);
        };
        if !(1..=MAX_ARCHIVE_BYTES).contains(&bytes) || target.as_str().len() > MAX_TARGET {
            return Err(ArchiveError::Limit);
        }
        destination
            .bind(target)
            .map_err(|_| ArchiveError::Binding)?;
        binding::path(function, target.path().as_str())?;
        let (kind, sink) = query::profile(target, region, validity)?;
        match kind {
            StreamKind::FiniteUpload => GetFunctionUploadURL::route(destination.locality()),
            StreamKind::FiniteDownload => GetFunctionDownloadURL::route(destination.locality()),
            _ => return Err(ArchiveError::Binding),
        }
        .map_err(|_| ArchiveError::Binding)?;
        let policy = StreamPolicy::new(kind, StreamFraming::Declared(bytes), sink, limits)
            .map_err(|_| ArchiveError::Limit)?;
        budget(bytes, limits, limits.max_chunk_bytes())?;
        let target = SecretBoxBytes::try_from_slice(target.as_str().as_bytes(), MAX_TARGET)
            .map_err(|_| ArchiveError::Allocation)?;
        Ok(Self {
            destination,
            function,
            target,
            bytes,
            validity,
            policy,
        })
    }

    /// The exact framing and progress limits used by the transfer.
    #[must_use]
    pub const fn policy(&self) -> StreamPolicy {
        self.policy
    }
}

impl fmt::Debug for ArchiveReview<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("ArchiveReview([redacted])")
    }
}

/// One approved PUT of an already packaged source. A partial write is possible.
/// Execution consumes this value even on cancellation or admission failure.
///
/// ```compile_fail,E0382
/// use cloud_sdk::{operation::PermitClock, transport::{BlockingStreamSource, BlockingTransferExecutor}};
/// use cloud_sdk_scaleway::control::archives::ArchiveUpload;
/// fn replay<S: BlockingStreamSource>(put: ArchiveUpload<'_, '_, S>,
///     executor: &impl BlockingTransferExecutor, clock: &impl PermitClock, bytes: &mut [u8]) {
///     let _ = put.execute_blocking(executor, clock, bytes);
///     let _ = put.execute_blocking(executor, clock, bytes);
/// }
/// ```
#[must_use]
pub struct ArchiveUpload<'a, 's, S> {
    review: ArchiveReview<'a>,
    source: &'s mut S,
    sha256: [u8; 32],
    cost: ArchiveCost,
}

/// One approved full GET into a caller-owned transactional sink.
/// A checked response cannot be used to approve a second read.
///
/// ```compile_fail,E0382
/// use cloud_sdk_scaleway::control::{ControlResponse, archives::{ArchiveReview, ArchiveCost},
///     functions::v1beta1::api::GetFunctionDownloadURL};
/// fn repeat(response: ControlResponse<GetFunctionDownloadURL>, cost: ArchiveCost,
///     first: ArchiveReview<'_>, second: ArchiveReview<'_>) {
///     let _ = response.approve_archive_download(first, None, cost);
///     let _ = response.approve_archive_download(second, None, cost);
/// }
/// ```
#[must_use]
pub struct ArchiveDownload<'a> {
    review: ArchiveReview<'a>,
    sha256: Option<[u8; 32]>,
    cost: ArchiveCost,
}

impl ControlResponse<GetFunctionUploadURL> {
    /// Consume the checked URL response and approve a single potentially
    /// billable replacement of staged code, not a deployment. Bind the source
    /// and independently reviewed SHA-256 of the entire compressed archive.
    /// No source bytes are read here.
    pub fn approve_archive_upload<'a, 's, S>(
        self,
        review: ArchiveReview<'a>,
        source: &'s mut S,
        sha256: [u8; 32],
        cost: ArchiveCost,
    ) -> Result<ArchiveUpload<'a, 's, S>, ArchiveError> {
        let data = self.data().map_err(|_| ArchiveError::Binding)?;
        review.check(
            self.archive.as_ref(),
            StreamKind::FiniteUpload,
            data.get(UploadURL::URL)
                .map_err(|_| ArchiveError::Binding)?,
            data.get(UploadURL::HEADERS)
                .map_err(|_| ArchiveError::Headers)?,
        )?;
        Ok(ArchiveUpload {
            review,
            source,
            sha256,
            cost,
        })
    }
}

impl ControlResponse<GetFunctionDownloadURL> {
    /// Consume the checked URL response and approve one potentially billable
    /// read of sensitive code. Supply the trusted SHA-256 when available.
    /// With `None` only length, framing and delivery are checked; quarantine
    /// those bytes until independently verified.
    pub fn approve_archive_download<'a>(
        self,
        review: ArchiveReview<'a>,
        sha256: Option<[u8; 32]>,
        cost: ArchiveCost,
    ) -> Result<ArchiveDownload<'a>, ArchiveError> {
        let data = self.data().map_err(|_| ArchiveError::Binding)?;
        review.check(
            self.archive.as_ref(),
            StreamKind::FiniteDownload,
            data.get(DownloadURL::URL)
                .map_err(|_| ArchiveError::Binding)?,
            data.get(DownloadURL::HEADERS)
                .map_err(|_| ArchiveError::Headers)?,
        )?;
        Ok(ArchiveDownload {
            review,
            sha256,
            cost,
        })
    }
}

fn scratch(bytes: &mut [u8]) -> SecretBuffer<'_> {
    cloud_sdk_sanitization::sanitize_bytes(bytes);
    SecretBuffer::new(bytes)
}

// Even without waits or short writes each chunk requires a read and a write,
// plus a final EOF observation. Reject impossible policies before dispatch.
fn budget(bytes: u64, limits: StreamLimits, capacity: usize) -> Result<(), ArchiveError> {
    let chunk =
        u64::try_from(capacity.min(limits.max_chunk_bytes())).map_err(|_| ArchiveError::Limit)?;
    let possible = limits
        .max_chunks()
        .min(limits.max_observations().saturating_sub(1) / 2);
    if bytes > chunk.saturating_mul(u64::from(possible)) {
        return Err(ArchiveError::Limit);
    }
    Ok(())
}

impl ArchiveReview<'_> {
    // SecretBoxBytes deliberately cannot lend a reference across an await.
    // Open a bounded, cleared-on-drop scratch view only after endpoint checks.
    fn transfer<'r>(
        &'r self,
        executor: &impl BoundTransport,
        clock: &(impl PermitClock + ?Sized),
        scratch: &SecretBuffer<'_>,
        target: &'r mut SecretBuffer<'_>,
        fields: &'r [RequestHeader<'r>],
    ) -> Result<PreparedTransfer<'r>, ArchiveFailure> {
        let reject = TransportFailure::not_sent;
        budget(self.bytes, self.policy.limits(), scratch.as_slice().len()).map_err(reject)?;
        self.destination
            .verify_transport(executor)
            .map_err(|_| reject(ArchiveError::Binding))?;
        let bytes = target
            .as_mut_slice()
            .get_mut(..self.target.len())
            .ok_or(reject(ArchiveError::Limit))?;
        self.target
            .copy_to_slice(bytes)
            .map_err(|_| reject(ArchiveError::Limit))?;
        let text = core::str::from_utf8(bytes).map_err(|_| reject(ArchiveError::Binding))?;
        let target = RequestTarget::new(text).map_err(|_| reject(ArchiveError::Binding))?;
        let method = match self.policy.kind() {
            StreamKind::FiniteUpload => Method::Put,
            StreamKind::FiniteDownload => Method::Get,
            _ => return Err(reject(ArchiveError::Binding)),
        };
        let request = TransportRequest::new(method, target)
            .with_headers(RequestHeaders::new(fields).map_err(|_| reject(ArchiveError::Headers))?);
        let transfer = PreparedTransfer::new(
            self.destination.identity(),
            request,
            TransferAuthorization::PresignedQuery,
            self.policy,
        )
        .map_err(|_| reject(ArchiveError::Binding))?;
        let now = clock.now();
        if now < self.validity.issued_at() || now >= self.validity.expires_at() {
            return Err(reject(ArchiveError::Validity));
        }
        Ok(transfer)
    }
}
