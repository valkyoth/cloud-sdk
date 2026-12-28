mod payload;
use payload::Payload;
mod permit;
use super::{
    Audio, Chat, CreateBatch, EmbeddingRequest, Error, Limits, ListBatch, RerankRequest,
    ResponseRequest,
};
use crate::{
    SCALEWAY_PROVIDER_ID,
    endpoint::{BoundTarget, Destination, GenerativePath},
    identity::{ProjectId, ResourceId},
    progress::{RateHeaders, RateScope},
    workflow::{self, Confirmation, OperationPolicy},
};
use cloud_sdk::{
    Method,
    authentication::{AuthenticationScopePolicy, MAX_SCOPE_VALUE_BYTES, ScopeValue},
    buffer::{encode_snapshot, encode_snapshot_bounded},
    operation::{
        ContentTypePolicy, CostIntent, OperationId, OperationImpact, OperationMetadata,
        PermitTimestamp, PreparedRequest, ProviderService, RequestBodySensitivity, RequestIdPolicy,
        RequestSemantics, ResponseBodyPolicy, ResponsePolicy, RetryEligibility,
    },
    retry::FingerprintHasher,
    transport::{
        HeaderName, MediaType, RawResponsePolicy, RequestHeader, RequestHeaders, RequestTarget,
        ResponseMediaPolicy, StatusCode, TransportRequest,
    },
};
use cloud_sdk_sanitization::{SecretBuffer, sanitize_bytes};
pub(super) use permit::Authority;
pub use permit::{Call, Permit, Plan};

/// Closed service operations. No arbitrary path or compatibility parameter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    /// Discover model identifiers for the default project.
    ListModels,
    /// Stateless Responses.
    CreateResponse,
    /// Chat completions.
    CreateChatCompletion,
    /// Embedding vectors.
    CreateEmbedding,
    /// Document relevance ranking.
    CreateRerank,
    /// Multipart audio transcription.
    CreateAudioTranscription,
    /// Submit an existing JSONL file.
    CreateBatch,
    /// List one page of batches.
    ListBatch,
    /// Observe one batch.
    GetBatch,
    /// Stop further processing, retaining partial results.
    CancelBatch,
    /// Remove a batch record but never its underlying files.
    DeleteBatch,
    /// Incremental multipart transcription.
    CreateAudioTranscriptionSse,
    /// Incremental chat completion.
    CreateChatCompletionSse,
    /// Incremental Responses output.
    CreateResponseSse,
}

/// Reviewed input. Request variants select both operation and decoder.
#[derive(Clone, Copy)]
pub enum Request<'a> {
    /// Default-project discovery; never silently changes project mode.
    ListModels,
    /// Generate a JSON response.
    Response(&'a ResponseRequest<'a>),
    /// Generate a chat completion.
    Chat(&'a Chat<'a>),
    /// Create vectors.
    Embedding(&'a EmbeddingRequest<'a>),
    /// Rank documents.
    Rerank(&'a RerankRequest<'a>),
    /// Transcribe a bounded audio upload.
    Audio(&'a Audio<'a>),
    /// Submit a reviewed file.
    CreateBatch(&'a CreateBatch<'a>),
    /// Request one after/limit page.
    ListBatch(ListBatch<'a>),
    /// Retrieve a batch by UUID.
    GetBatch(ResourceId<'a>),
    /// Cancel processing, requiring destructive confirmation and a cost ceiling.
    CancelBatch(ResourceId<'a>),
    /// Delete the record, requiring destructive confirmation.
    DeleteBatch(ResourceId<'a>),
    /// Transcribe into events, using a distinct single-use permit.
    AudioStream(&'a Audio<'a>),
    /// Generate chat events.
    ChatStream(&'a Chat<'a>),
    /// Generate Responses events.
    ResponseStream(&'a ResponseRequest<'a>),
}

impl Operation {
    /// True only for requests requiring a live event exchange.
    #[must_use]
    pub const fn streaming(self) -> bool {
        matches!(
            self,
            Self::CreateAudioTranscriptionSse
                | Self::CreateChatCompletionSse
                | Self::CreateResponseSse
        )
    }

    fn route(self) -> (&'static str, &'static str, Method) {
        match self {
            Self::ListModels => ("list_models", "/v1/models", Method::Get),
            Self::CreateResponse => ("create_response", "/v1/responses", Method::Post),
            Self::CreateChatCompletion => (
                "create_chat_completion",
                "/v1/chat/completions",
                Method::Post,
            ),
            Self::CreateEmbedding => ("create_embedding", "/v1/embeddings", Method::Post),
            Self::CreateRerank => ("create_rerank", "/v1/rerank", Method::Post),
            Self::CreateAudioTranscription => (
                "create_audio_transcription",
                "/v1/audio/transcriptions",
                Method::Post,
            ),
            Self::CreateBatch => ("create_batch", "/v1/batches", Method::Post),
            Self::ListBatch => ("list_batch", "/v1/batches", Method::Get),
            Self::GetBatch => ("get_batch", "/v1/batches/", Method::Get),
            Self::CancelBatch => ("cancel_batch", "/v1/batches/", Method::Post),
            Self::DeleteBatch => ("delete_batch", "/v1/batches/", Method::Delete),
            Self::CreateAudioTranscriptionSse => (
                "create_audio_transcription_sse",
                "/v1/audio/transcriptions",
                Method::Post,
            ),
            Self::CreateChatCompletionSse => (
                "create_chat_completion_sse",
                "/v1/chat/completions",
                Method::Post,
            ),
            Self::CreateResponseSse => ("create_response_sse", "/v1/responses", Method::Post),
        }
    }

    fn policy(self, destination: Destination<'_>) -> Result<OperationPolicy, Error> {
        let (id, _, method) = self.route();
        let (impact, semantics, cost) = match self {
            Self::CancelBatch => (
                OperationImpact::Destructive,
                RequestSemantics::NonIdempotent,
                CostIntent::MayIncurCost,
            ),
            Self::DeleteBatch => (
                OperationImpact::Destructive,
                RequestSemantics::NonIdempotent,
                CostIntent::NoKnownCost,
            ),
            Self::ListModels | Self::GetBatch | Self::ListBatch => (
                OperationImpact::ReadOnly,
                RequestSemantics::Safe,
                CostIntent::NoKnownCost,
            ),
            _ => (
                OperationImpact::Mutation,
                RequestSemantics::NonIdempotent,
                CostIntent::MayIncurCost,
            ),
        };
        let metadata = OperationMetadata::new(
            impact,
            semantics,
            RetryEligibility::Never,
            cost,
            RequestIdPolicy::Discard,
        )
        .map_err(|_| Error::Binding)?;
        let policy = OperationPolicy::new(
            destination.service(),
            OperationId::new(id).map_err(|_| Error::Binding)?,
            method,
            metadata,
        );
        Ok(
            if impact == OperationImpact::Destructive || self == Self::CreateBatch {
                policy.require_remote_check()
            } else {
                policy
            },
        )
    }
}

/// A service and project quota partition that can outlive individual requests.
pub fn rate_scope(project: ProjectId<'_>) -> Result<RateScope<'_>, Error> {
    let dst = Destination::generative(project, GenerativePath::DefaultProject)
        .map_err(|_| Error::Binding)?;
    Ok(RateScope::new(
        dst.service(),
        ScopeValue::new(project.as_str()).map_err(|_| Error::Binding)?,
    ))
}

/// Reusable, cleared metadata storage for preparation. The body is separate.
pub struct Workspace {
    target: [u8; 512],
    media: [u8; 100],
    audience: [u8; MAX_SCOPE_VALUE_BYTES],
}

impl Default for Workspace {
    fn default() -> Self {
        Self {
            target: [0; 512],
            media: [0; 100],
            audience: [0; MAX_SCOPE_VALUE_BYTES],
        }
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        sanitize_bytes(&mut self.target);
        sanitize_bytes(&mut self.media);
        sanitize_bytes(&mut self.audience);
    }
}

impl<'a> Request<'a> {
    /// The exact operation reviewed for this request.
    #[must_use]
    pub const fn operation(self) -> Operation {
        match self {
            Self::ListModels => Operation::ListModels,
            Self::Response(_) => Operation::CreateResponse,
            Self::Chat(_) => Operation::CreateChatCompletion,
            Self::Embedding(_) => Operation::CreateEmbedding,
            Self::Rerank(_) => Operation::CreateRerank,
            Self::Audio(_) => Operation::CreateAudioTranscription,
            Self::CreateBatch(_) => Operation::CreateBatch,
            Self::ListBatch(_) => Operation::ListBatch,
            Self::GetBatch(_) => Operation::GetBatch,
            Self::CancelBatch(_) => Operation::CancelBatch,
            Self::DeleteBatch(_) => Operation::DeleteBatch,
            Self::ChatStream(_) => Operation::CreateChatCompletionSse,
            Self::ResponseStream(_) => Operation::CreateResponseSse,
            Self::AudioStream(_) => Operation::CreateAudioTranscriptionSse,
        }
    }

    /// Validate and write exactly once into guarded caller storage. The whole
    /// body slice is cleared on error or when the prepared request is dropped.
    pub fn prepare(
        self,
        project: ProjectId<'a>,
        mode: GenerativePath,
        limits: Limits,
        work: &'a mut Workspace,
        body: &'a mut [u8],
    ) -> Result<Prepared<'a>, Error> {
        sanitize_bytes(body);
        limits.check()?;
        let destination = Destination::generative(project, mode).map_err(|_| Error::Binding)?;
        let policy = self.operation().policy(destination)?;
        let len = encode_snapshot(
            (self, mode, project),
            &mut work.target,
            Error::Limit,
            |(request, mode, id), w| {
                if mode == GenerativePath::Project {
                    w.byte(b'/')?;
                    w.string(id.as_str())?;
                }
                w.string(request.operation().route().1)?;
                match request {
                    Self::GetBatch(id) | Self::DeleteBatch(id) => w.string(id.as_str()),
                    Self::CancelBatch(id) => {
                        w.string(id.as_str())?;
                        w.string("/cancel")
                    }
                    Self::ListBatch(options) => options.query(w),
                    _ => Ok(()),
                }
            },
        )?;
        let path = core::str::from_utf8(work.target.get(..len).ok_or(Error::Limit)?)
            .map_err(|_| Error::Input)?;
        let target = RequestTarget::new(path).map_err(|_| Error::Input)?;
        let bound = destination.bind(target).map_err(|_| Error::Binding)?;
        let auth = destination
            .authentication(&mut work.audience)
            .map_err(|_| Error::Binding)?
            .policy();
        let (body, media) = self.payload(project, body, &mut work.media, limits)?;
        let fields = [
            RequestHeader::accept(if self.operation().streaming() {
                MediaType::EVENT_STREAM
            } else {
                MediaType::JSON
            }),
            RequestHeader::new("content-type", media).map_err(|_| Error::Binding)?,
        ];
        let rate = rate_scope(project)?;
        Ok(Prepared {
            context: Context {
                request: self,
                mode,
                limits,
                bound,
                auth,
                rate,
            },
            body,
            fields,
            policy,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Context<'a> {
    pub(super) request: Request<'a>,
    pub(super) mode: GenerativePath,
    pub(super) limits: Limits,
    pub(super) bound: BoundTarget<'a>,
    pub(super) auth: AuthenticationScopePolicy<'a>,
    pub(super) rate: RateScope<'a>,
}

/// Protected prepared operation. This is not a permit.
#[must_use]
pub struct Prepared<'a> {
    context: Context<'a>,
    body: Payload<'a>,
    fields: [RequestHeader<'a>; 2],
    policy: OperationPolicy,
}

impl Prepared<'_> {
    /// Project-specific quota partition for constructing a C12 gate.
    #[must_use]
    pub const fn rate_scope(&self) -> RateScope<'_> {
        self.context.rate
    }

    /// Operation's required risk and fixed HTTP metadata.
    #[must_use]
    pub const fn policy(&self) -> OperationPolicy {
        self.policy
    }

    /// Review the exact method, target, headers and protected body. Copies
    /// made by the callback remain the caller's responsibility.
    pub fn review<T>(&self, inspect: impl FnOnce(TransportRequest<'_>) -> T) -> Result<T, Error> {
        Ok(inspect(self.wire()?))
    }

    fn wire(&self) -> Result<TransportRequest<'_>, Error> {
        let headers = self
            .fields
            .get(..if self.body.bytes().is_empty() { 1 } else { 2 })
            .ok_or(Error::Binding)?;
        Ok(
            TransportRequest::new(self.policy.method(), self.context.bound.target())
                .with_headers(RequestHeaders::new(headers).map_err(|_| Error::Binding)?)
                .with_body(self.body.bytes()),
        )
    }

    fn bind(&self) -> Result<workflow::BoundOperation<'_>, Error> {
        let destination = self.context.bound.destination();
        let service = ProviderService::new(
            SCALEWAY_PROVIDER_ID,
            destination.service(),
            destination.policy(),
        );
        let limit = self.context.limits.response;
        let streaming = self.context.request.operation().streaming();
        let media = if streaming {
            &[MediaType::EVENT_STREAM]
        } else {
            &[MediaType::JSON]
        };
        let success = ResponsePolicy::new(
            &[StatusCode::OK],
            ContentTypePolicy::Required(media),
            if streaming {
                ResponseBodyPolicy::Optional
            } else {
                ResponseBodyPolicy::Required
            },
            if streaming { 0 } else { limit },
        )
        .map_err(|_| Error::Binding)?;
        let names = RateHeaders::Generative.names();
        let mut retained = alloc::vec::Vec::new();
        retained
            .try_reserve_exact(names.len().saturating_add(4))
            .map_err(|_| Error::Limit)?;
        retained.push(HeaderName::new("content-type").map_err(|_| Error::Binding)?);
        for name in names {
            retained.push(HeaderName::new(name).map_err(|_| Error::Binding)?);
        }
        if self.context.request.operation() == Operation::ListBatch {
            for name in crate::progress::PageObservation::HEADER_NAMES {
                retained.push(HeaderName::new(name).map_err(|_| Error::Binding)?);
            }
        }
        let raw = RawResponsePolicy::new(
            limit,
            limit.min(if streaming { 4096 } else { 65_536 }),
            ResponseMediaPolicy::Required(media),
            ResponseMediaPolicy::Optional(&[MediaType::JSON]),
            &retained,
            0,
        )
        .map_err(|_| Error::Binding)?;
        let req = PreparedRequest::new(
            self.wire()?,
            service,
            self.policy.metadata(),
            success,
            self.context.auth,
            raw,
            RequestBodySensitivity::Sensitive,
        )
        .map_err(|_| Error::Binding)?
        .with_operation_id(self.policy.operation());
        self.policy.bind(req).map_err(Error::Workflow)
    }

    /// Admit only an ordinary, non-billable inventory read.
    pub fn read(&self) -> Result<Call<'_, '_>, Error> {
        Ok(Call {
            context: self.context,
            authority: Authority::Read(self.bind()?.read().map_err(Error::Workflow)?),
        })
    }

    /// Confirm sensitive wire bytes with the caller's admitted strong digest.
    /// No exact plaintext fallback, replay or automatic approval is used.
    pub fn confirm<'a, H: FingerprintHasher>(
        &'a self,
        decision: Confirmation<'a>,
        scratch: &mut [u8],
        digest: &'a mut [u8],
        hasher: &H,
    ) -> Result<Plan<'a>, Error> {
        let inner = self
            .bind()?
            .confirm(decision)
            .map_err(Error::Workflow)?
            .digest(scratch, digest, hasher)
            .map_err(|_| Error::Fingerprint)?;
        Ok(Plan {
            inner,
            context: self.context,
        })
    }
}
