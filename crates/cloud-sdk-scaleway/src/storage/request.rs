use super::{Action, Error, ObjectKey, Result, Storage, Text, text::reserve};
use crate::identity::SCALEWAY_PROVIDER_ID;
use alloc::vec::Vec;
use cloud_sdk::{
    Method,
    operation::{
        ContentTypePolicy, CostIntent, OperationId, OperationImpact, OperationMetadata,
        PreparedRequest, ProviderService, RequestBodySensitivity, RequestIdPolicy,
        RequestSemantics, ResponseBodyPolicy, ResponsePolicy, RetryEligibility,
    },
    transport::{
        HeaderName, MediaType, RawResponsePolicy, RequestHeader, RequestHeaders,
        ResponseMediaPolicy, StatusCode, TransportRequest, TransportResponse,
    },
};

/// Explicit approval of the request's effect and any associated service cost.
/// No variant authorizes retries or redirect following.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Intent {
    /// Observe state, including preflight.
    Read,
    /// Create, upload or replace ordinary data.
    Write,
    /// Remove data or replace a potentially destructive configuration.
    Destroy,
    /// Change access, publishing, encryption or retention controls.
    Security,
    /// Opt in to a potentially irreversible change.
    Irreversible,
    /// Explicitly bypass governance retention for this request only.
    BypassGovernance,
    /// Deliberately expose public or wildcard authority.
    Publish,
    /// Remove protection or revoke a restricting policy.
    RemoveProtection,
}

pub(super) struct Rules<'a> {
    pub statuses: &'static [StatusCode],
    pub media: Vec<MediaType<'a>>,
    pub headers: Vec<HeaderName<'a>>,
    pub limit: usize,
}

#[derive(Clone, Copy)]
pub(super) enum Check<'a> {
    None,
    Buckets(super::bucket::ListBuckets<'a>),
    Read(super::object::Read<'a>),
    Batch(&'a [super::object::Object<'a>]),
    Preflight(super::object::Preflight<'a>),
    Copy(Option<super::object::Version<'a>>),
    Page(super::object::Listing<'a>, super::object::Page<'a>),
    Create(super::multipart::Plan),
    Uploads(super::multipart::UploadPage<'a>),
    Future(crate::wire::scalar::Timestamp),
}

pub(super) struct Data<'a> {
    pub check: Check<'a>,
    pub client: Storage<'a>,
    pub action: Action,
    pub intent: Intent,
    pub key: Option<ObjectKey<'a>>,
    pub target: Text,
    pub headers: Vec<(Text, Text)>,
    pub payload: &'a [u8],
    pub document: Option<Text>,
    pub binary: Option<super::Bytes>,
    pub version: Option<super::object::Version<'a>>,
    pub session: Option<&'a super::multipart::Session>,
    pub rules: Rules<'a>,
}

impl Data<'_> {
    pub fn body(&self) -> &[u8] {
        if let Some(binary) = &self.binary {
            return binary.as_bytes();
        }
        self.document
            .as_ref()
            .map_or(self.payload, |t| t.as_str().as_bytes())
    }

    pub fn entries(&self) -> Result<Vec<RequestHeader<'_>>> {
        let mut entries = reserve(self.headers.len())?;
        for (name, value) in &self.headers {
            entries.push(
                RequestHeader::sensitive(name.as_str(), value.as_str())
                    .map_err(|_| Error::Input)?,
            );
        }
        Ok(entries)
    }

    pub fn snapshot<'r>(
        &'r self,
        headers: &'r [RequestHeader<'r>],
        errors: &'r [MediaType<'r>],
    ) -> Result<PreparedRequest<'r>> {
        self.snapshot_body(headers, errors, self.body())
    }

    pub fn snapshot_body<'r>(
        &'r self,
        headers: &'r [RequestHeader<'r>],
        errors: &'r [MediaType<'r>],
        body: &'r [u8],
    ) -> Result<PreparedRequest<'r>> {
        let request = TransportRequest::new(
            self.action.method(),
            self.client.checked_target(&self.target)?,
        )
        .with_body(body)
        .with_headers(RequestHeaders::new(headers).map_err(|_| Error::Input)?);
        let service = ProviderService::new(
            SCALEWAY_PROVIDER_ID,
            self.client.destination.service(),
            self.client.destination.policy(),
        );
        let impact = match self.intent {
            Intent::Read if self.action.method() != Method::Options => OperationImpact::ReadOnly,
            Intent::Read | Intent::Write => OperationImpact::Mutation,
            _ => OperationImpact::Destructive,
        };
        let semantics = if impact == OperationImpact::ReadOnly {
            RequestSemantics::Safe
        } else {
            RequestSemantics::NonIdempotent
        };
        let metadata = OperationMetadata::new(
            impact,
            semantics,
            RetryEligibility::Never,
            CostIntent::MayIncurCost,
            RequestIdPolicy::Discard,
        )
        .map_err(|_| Error::Input)?;
        let rules = &self.rules;
        let raw = RawResponsePolicy::new(
            rules.limit,
            super::ERROR_LIMIT,
            ResponseMediaPolicy::Optional(&rules.media),
            ResponseMediaPolicy::Optional(errors),
            &rules.headers,
            1,
        )
        .map_err(|_| Error::Input)?;
        // This signing snapshot never leaves the provider. The static policy
        // is for a body after media removal. Dynamic media (including caller-
        // selected binary types) is checked both at raw intake and in decode.
        let response = ResponsePolicy::new(
            rules.statuses,
            ContentTypePolicy::Forbidden,
            ResponseBodyPolicy::Optional,
            rules.limit,
        )
        .map_err(|_| Error::Input)?;
        let operation = OperationId::new(self.action.operation()).map_err(|_| Error::Input)?;
        Ok(PreparedRequest::new(
            request,
            service,
            metadata,
            response,
            self.client.binding.policy(),
            raw,
            RequestBodySensitivity::Sensitive,
        )
        .map_err(|_| Error::Input)?
        .with_operation_id(operation))
    }
}

pub(super) type Decoder<T> = fn(&Data<'_>, &TransportResponse<'_, '_>) -> Result<T>;

/// Immutable, typed preparation with a closed request constructor and decoder.
/// Inspect it and authorize the exact action and cost before dispatch.
#[must_use]
pub struct Request<'a, T> {
    pub(super) data: Data<'a>,
    pub(super) decode: Decoder<T>,
}

impl<'a, T> Request<'a, T> {
    /// Operation selected by the typed constructor.
    #[must_use]
    pub const fn action(&self) -> Action {
        self.data.action
    }

    /// Bound client, including project, address and region.
    #[must_use]
    pub const fn storage(&self) -> Storage<'a> {
        self.data.client
    }

    /// Object identity, if this operation names a single key.
    #[must_use]
    pub const fn key(&self) -> Option<ObjectKey<'a>> {
        self.data.key
    }

    /// Exact pre-signing origin-form path and query. May contain sensitive identifiers.
    #[must_use]
    pub fn target(&self) -> &str {
        self.data.target.as_str()
    }

    /// Pre-signing header value. Treat metadata and copy sources as sensitive.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.data
            .headers
            .iter()
            .find(|(k, _)| k.as_str().eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// Exact pre-signing payload. For a streaming request this is empty.
    #[must_use]
    pub fn body(&self) -> &[u8] {
        self.data.body()
    }

    /// Maximum success or error bytes for this operation.
    #[must_use]
    pub fn response_capacity(&self) -> usize {
        self.data.rules.limit.max(super::ERROR_LIMIT)
    }

    /// Authorize one attempt. Compare the action and effect with an independent
    /// caller decision; consumption prevents using approval for a different request.
    pub fn approve(
        self,
        action: Action,
        intent: Intent,
        budget: super::Budget,
    ) -> Result<Approved<'a, T>> {
        if action != self.action() || intent != self.data.intent {
            return Err(Error::Consent);
        }
        if let Check::Future(until) = self.data.check
            && u64::try_from(until.seconds()).map_err(|_| Error::Consent)?
                < budget.validity.expires_at().as_seconds()
        {
            return Err(Error::Consent);
        }
        Ok(Approved(self, budget))
    }
}

/// Single-use approval, bound to one immutable target, payload and decoder.
#[must_use]
pub struct Approved<'a, T>(pub(super) Request<'a, T>, pub(super) super::Budget);
