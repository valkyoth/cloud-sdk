use alloc::vec::Vec;
use cloud_sdk::{
    Method,
    operation::{
        ContentTypePolicy, CostIntent, OperationId, OperationImpact, OperationMetadata,
        PreparedRequest, ProviderService, RequestBodySensitivity, RequestIdPolicy,
        RequestSemantics, ResponseBodyPolicy, ResponsePolicy, RetryEligibility,
    },
    operation_id,
    transport::{
        HeaderName, MAX_RAW_RESPONSE_BODY_BYTES, MediaType, RawResponsePolicy, RequestHeader,
        RequestHeaders, RequestTarget, ResponseMediaPolicy, StatusCode, TransportRequest,
    },
};

use crate::identity::SCALEWAY_PROVIDER_ID;

use super::{
    Blob, Digest, Error, MAX_MANIFEST_BYTES, ManifestType, Repository, manifest::ACCEPT,
    target::Target, upload::Progress,
};

pub(super) const ERROR_BYTES: usize = 16 * 1024;
const OCTETS: &str = "application/octet-stream";
const INFO: &[MediaType<'static>] = &[MediaType::JSON, MediaType::TEXT_PLAIN];
const BLOBS: &[MediaType<'static>] = &[media(OCTETS)];
const MANIFESTS: &[MediaType<'static>] = &[
    media(ManifestType::Oci.as_str()),
    media(ManifestType::OciIndex.as_str()),
    media(ManifestType::Docker.as_str()),
    media(ManifestType::DockerList.as_str()),
];

const fn media(value: &'static str) -> MediaType<'static> {
    match MediaType::new(value) {
        Ok(media) => media,
        Err(_) => unreachable!(),
    }
}

/// Exact public operations admitted by the Scaleway Distribution inventory.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    /// Check Distribution v2 support (end-1).
    Check,
    /// Retrieve verified blob content (end-2).
    GetBlob,
    /// Read blob metadata (end-2).
    HeadBlob,
    /// Retrieve a manifest or index (end-3).
    GetManifest,
    /// Read manifest metadata (end-3).
    HeadManifest,
    /// Begin a chunked upload (end-4a).
    StartUpload,
    /// Append one chunk (end-5).
    AppendChunk,
    /// Close a session, optionally sending the final bytes (end-6).
    FinishUpload,
    /// Publish an exact manifest or index (end-7).
    PutManifest,
}

impl Operation {
    /// Exact method for this operation.
    #[must_use]
    pub const fn method(self) -> Method {
        match self {
            Self::Check | Self::GetBlob | Self::GetManifest => Method::Get,
            Self::HeadBlob | Self::HeadManifest => Method::Head,
            Self::StartUpload => Method::Post,
            Self::AppendChunk => Method::Patch,
            Self::FinishUpload | Self::PutManifest => Method::Put,
        }
    }

    /// Stable identifier used in prepared metadata.
    #[must_use]
    pub const fn id(self) -> OperationId {
        match self {
            Self::Check => operation_id!("registry_check"),
            Self::GetBlob => operation_id!("registry_get_blob"),
            Self::HeadBlob => operation_id!("registry_head_blob"),
            Self::GetManifest => operation_id!("registry_get_manifest"),
            Self::HeadManifest => operation_id!("registry_head_manifest"),
            Self::StartUpload => operation_id!("registry_start_upload"),
            Self::AppendChunk => operation_id!("registry_append_chunk"),
            Self::FinishUpload => operation_id!("registry_finish_upload"),
            Self::PutManifest => operation_id!("registry_put_manifest"),
        }
    }

    /// The one allowed final status.
    #[must_use]
    pub const fn status(self) -> StatusCode {
        match self {
            Self::StartUpload | Self::AppendChunk => StatusCode::ACCEPTED,
            Self::FinishUpload | Self::PutManifest => StatusCode::CREATED,
            _ => StatusCode::OK,
        }
    }

    /// Whether this operation may mutate state and incur storage costs.
    #[must_use]
    pub const fn is_write(self) -> bool {
        matches!(
            self,
            Self::StartUpload | Self::AppendChunk | Self::FinishUpload | Self::PutManifest
        )
    }

    pub(super) const fn head(self) -> bool {
        matches!(self, Self::HeadBlob | Self::HeadManifest)
    }

    pub(super) fn metadata(self) -> Result<OperationMetadata, Error> {
        let (impact, semantics, cost) = if self.is_write() {
            let semantics = if self == Self::PutManifest {
                RequestSemantics::Idempotent
            } else {
                RequestSemantics::NonIdempotent
            };
            (
                OperationImpact::Mutation,
                semantics,
                CostIntent::MayIncurCost,
            )
        } else {
            (
                OperationImpact::ReadOnly,
                RequestSemantics::Safe,
                CostIntent::NoKnownCost,
            )
        };
        OperationMetadata::new(
            impact,
            semantics,
            RetryEligibility::Never,
            cost,
            RequestIdPolicy::Discard,
        )
        .map_err(|_| Error::Policy)
    }
}

pub(super) enum Action {
    Check,
    GetBlob(Digest, usize, Option<u64>),
    HeadBlob(Digest),
    GetManifest(Option<Digest>),
    HeadManifest(Option<Digest>),
    Start(Blob),
    Append(Progress),
    Finish(Blob),
    Publish(ManifestType, Blob),
}

impl Action {
    pub fn operation(&self) -> Operation {
        match self {
            Self::Check => Operation::Check,
            Self::GetBlob(..) => Operation::GetBlob,
            Self::HeadBlob(_) => Operation::HeadBlob,
            Self::GetManifest(_) => Operation::GetManifest,
            Self::HeadManifest(_) => Operation::HeadManifest,
            Self::Start(_) => Operation::StartUpload,
            Self::Append(_) => Operation::AppendChunk,
            Self::Finish(_) => Operation::FinishUpload,
            Self::Publish(..) => Operation::PutManifest,
        }
    }

    fn success_limit(&self) -> usize {
        match self {
            Self::GetBlob(_, max, _) => *max,
            Self::GetManifest(_) => MAX_MANIFEST_BYTES,
            Self::HeadBlob(_) | Self::HeadManifest(_) => 0,
            _ => ERROR_BYTES,
        }
    }

    pub fn expected_digest(&self) -> Option<Digest> {
        match self {
            Self::GetBlob(digest, ..) | Self::HeadBlob(digest) => Some(*digest),
            Self::GetManifest(expected) | Self::HeadManifest(expected) => *expected,
            Self::Finish(blob) | Self::Publish(_, blob) => Some(blob.digest),
            _ => None,
        }
    }
}

pub(super) struct Plan<'a> {
    pub repo: Repository<'a>,
    pub action: Action,
    pub target: Target,
    pub range: Option<Target>,
}

impl Plan<'_> {
    pub fn headers(&self) -> Result<Vec<RequestHeader<'_>>, Error> {
        let mut headers = Vec::new();
        headers.try_reserve_exact(3).map_err(|_| Error::Limit)?;
        let mut add = |name, value| -> Result<(), Error> {
            headers.push(RequestHeader::new(name, value).map_err(|_| Error::Policy)?);
            Ok(())
        };
        add("accept-encoding", "identity")?;
        match self.action {
            Action::GetManifest(_) | Action::HeadManifest(_) => add("accept", ACCEPT)?,
            Action::Publish(kind, _) => add("content-type", kind.as_str())?,
            Action::Append(_) | Action::Finish(_) if self.range.is_some() => {
                add("content-type", OCTETS)?;
                add(
                    "content-range",
                    self.range.as_ref().ok_or(Error::Range)?.as_str(),
                )?;
            }
            _ => {}
        }
        Ok(headers)
    }

    pub fn prepare<'r>(
        &'r self,
        body: &'r [u8],
        headers: &'r [RequestHeader<'r>],
        scratch: &'r mut [u8],
    ) -> Result<PreparedRequest<'r>, Error> {
        let destination = self.repo.destination();
        let binding = destination
            .authentication(scratch)
            .map_err(|_| Error::Binding)?;
        let target = RequestTarget::new(self.target.as_str()).map_err(|_| Error::Binding)?;
        let bound = destination.bind(target).map_err(|_| Error::Binding)?;
        let op = self.action.operation();
        let request = TransportRequest::new(op.method(), bound.target())
            .with_body(body)
            .with_headers(RequestHeaders::new(headers).map_err(|_| Error::Policy)?);
        let service = ProviderService::new(
            SCALEWAY_PROVIDER_ID,
            destination.service(),
            destination.policy(),
        );
        let (response, raw) = policies(op, self.action.success_limit())?;
        PreparedRequest::new(
            request,
            service,
            op.metadata()?,
            response,
            binding.policy(),
            raw,
            RequestBodySensitivity::Sensitive,
        )
        .map(|request| request.with_operation_id(op.id()))
        .map_err(|_| Error::Policy)
    }
}

fn policies(
    op: Operation,
    max: usize,
) -> Result<(ResponsePolicy, RawResponsePolicy<'static>), Error> {
    if max > MAX_RAW_RESPONSE_BODY_BYTES {
        return Err(Error::Limit);
    }
    let statuses: &'static [_] = match op.status() {
        StatusCode::ACCEPTED => &[StatusCode::ACCEPTED],
        StatusCode::CREATED => &[StatusCode::CREATED],
        _ => &[StatusCode::OK],
    };
    let (typed, wire, shape) = match op {
        Operation::GetManifest => (
            ContentTypePolicy::Required(MANIFESTS),
            ResponseMediaPolicy::Required(MANIFESTS),
            ResponseBodyPolicy::Required,
        ),
        _ => {
            let media = match op {
                Operation::HeadManifest => MANIFESTS,
                Operation::HeadBlob | Operation::GetBlob => BLOBS,
                _ => INFO,
            };
            (
                ContentTypePolicy::Optional(media),
                ResponseMediaPolicy::Optional(media),
                ResponseBodyPolicy::Optional,
            )
        }
    };
    let response = ResponsePolicy::new(statuses, typed, shape, max).map_err(|_| Error::Policy)?;
    let header = |name| HeaderName::new(name).map_err(|_| Error::Policy);
    let raw = RawResponsePolicy::new(
        max,
        ERROR_BYTES,
        wire,
        ResponseMediaPolicy::Optional(INFO),
        &[
            header("content-type")?,
            header("content-length")?,
            header("content-encoding")?,
            header("content-range")?,
            header("docker-content-digest")?,
            header("docker-upload-uuid")?,
            header("link")?,
            header("location")?,
            header("oci-chunk-min-length")?,
            header("range")?,
            header("www-authenticate")?,
        ],
        2,
    )
    .map_err(|_| Error::Policy)?;
    Ok((response, raw))
}
