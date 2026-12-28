use super::{Chat, EmbeddingRequest, Error, Limits, RerankRequest, ResponseRequest};
use crate::{
    SCALEWAY_PROVIDER_ID,
    endpoint::{BoundTarget, Destination, GenerativePath},
    identity::ProjectId,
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
}

impl Operation {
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
        }
    }

    fn policy(self, destination: Destination<'_>) -> Result<OperationPolicy, Error> {
        let (id, _, method) = self.route();
        let (impact, semantics, cost) = match self {
            Self::ListModels => (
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
        Ok(OperationPolicy::new(
            destination.service(),
            OperationId::new(id).map_err(|_| Error::Binding)?,
            method,
            metadata,
        ))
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
    audience: [u8; MAX_SCOPE_VALUE_BYTES],
}

impl Default for Workspace {
    fn default() -> Self {
        Self {
            target: [0; 512],
            audience: [0; MAX_SCOPE_VALUE_BYTES],
        }
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        sanitize_bytes(&mut self.target);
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
        let mut body = SecretBuffer::new(body);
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
                w.string(request.operation().route().1)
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
        let size = encode_snapshot_bounded(
            (self, limits),
            body.as_mut_slice(),
            limits.request.min(8_388_608),
            Error::Limit,
            |(req, budget), out| match req {
                Self::ListModels => Ok(()),
                Self::Chat(req) => req.encode(out, budget, false),
                Self::Response(req) => req.encode(out, budget, false),
                Self::Embedding(req) => req.encode(out),
                Self::Rerank(req) => req.encode(out),
            },
        )?;
        let fields = [
            RequestHeader::new("accept", "application/json").map_err(|_| Error::Binding)?,
            RequestHeader::new("content-type", "application/json").map_err(|_| Error::Binding)?,
        ];
        let rate = rate_scope(project)?;
        Ok(Prepared {
            context: Context {
                request: self,
                limits,
                bound,
                auth,
                rate,
            },
            body,
            size,
            fields,
            policy,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Context<'a> {
    pub(super) request: Request<'a>,
    pub(super) limits: Limits,
    pub(super) bound: BoundTarget<'a>,
    pub(super) auth: AuthenticationScopePolicy<'a>,
    pub(super) rate: RateScope<'a>,
}

/// Protected prepared operation. This is not a permit.
#[must_use]
pub struct Prepared<'a> {
    context: Context<'a>,
    body: SecretBuffer<'a>,
    size: usize,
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
            .get(..if self.size == 0 { 1 } else { 2 })
            .ok_or(Error::Binding)?;
        Ok(
            TransportRequest::new(self.policy.method(), self.context.bound.target())
                .with_headers(RequestHeaders::new(headers).map_err(|_| Error::Binding)?)
                .with_body(self.body.as_slice().get(..self.size).ok_or(Error::Limit)?),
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
        let media = &[MediaType::JSON];
        let success = ResponsePolicy::new(
            &[StatusCode::OK],
            ContentTypePolicy::Required(media),
            ResponseBodyPolicy::Required,
            limit,
        )
        .map_err(|_| Error::Binding)?;
        let names = RateHeaders::Generative.names();
        let mut retained = alloc::vec::Vec::new();
        retained
            .try_reserve_exact(names.len().saturating_add(1))
            .map_err(|_| Error::Limit)?;
        retained.push(HeaderName::new("content-type").map_err(|_| Error::Binding)?);
        for name in names {
            retained.push(HeaderName::new(name).map_err(|_| Error::Binding)?);
        }
        let raw = RawResponsePolicy::new(
            limit,
            limit.min(65_536),
            ResponseMediaPolicy::Required(media),
            ResponseMediaPolicy::Optional(media),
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

/// A single-use confirmed plan.
#[must_use]
pub struct Plan<'a> {
    inner: workflow::ConfirmedPlan<'a>,
    context: Context<'a>,
}
impl Plan<'_> {
    /// Mint exactly one permit. Time is checked again at reservation and send.
    pub fn authorize(&mut self, now: PermitTimestamp) -> Result<Permit<'_>, Error> {
        Ok(Permit {
            inner: self.inner.authorize(now).map_err(Error::Permit)?,
            context: self.context,
        })
    }
}

/// Retain this owner across cancellation and reconciliation.
#[must_use]
pub struct Permit<'a> {
    inner: workflow::Permit<'a>,
    context: Context<'a>,
}
impl<'a> Permit<'a> {
    /// Reserve the exact original bytes before constructing a future.
    pub fn begin(&mut self, now: PermitTimestamp) -> Result<Call<'_, 'a>, Error> {
        Ok(Call {
            context: self.context,
            authority: Authority::Approved(self.inner.begin(now).map_err(Error::Permit)?),
        })
    }
    /// HTTP delivery state, independent of successful application-level decoding.
    #[must_use]
    pub const fn delivery(&self) -> workflow::Delivery {
        self.inner.delivery()
    }
    /// Reconcile a possible effect after independent observation.
    pub fn reconciliation(&mut self) -> Result<workflow::Reconciliation<'_, 'a>, Error> {
        self.inner.reconciliation().map_err(Error::Permit)
    }
}

// Reading needs the inline, bounded raw response policy. Avoid a fallible
// heap allocation just to hold the larger variant for one dispatch.
#[allow(clippy::large_enum_variant)]
pub(super) enum Authority<'p, 'a> {
    Read(workflow::ReadRequest<'a>),
    Approved(workflow::Attempt<'p, 'a>),
}

/// A single authorized call, inseparable from its originally selected decoder.
#[must_use]
pub struct Call<'p, 'a> {
    pub(super) context: Context<'a>,
    pub(super) authority: Authority<'p, 'a>,
}
