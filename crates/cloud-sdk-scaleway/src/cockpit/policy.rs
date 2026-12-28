use super::{
    Action, Bounds, Budget, Error, Prepared, Response,
    catalog::{Body, Reply},
    response,
};
use crate::{
    SCALEWAY_PROVIDER_ID,
    endpoint::Destination,
    transfer::buffered::PlanSha256,
    workflow::{Confirmation, ConfirmedPlan, OperationPolicy, Risk, WorkflowScope},
};
use cloud_sdk::{
    Method,
    authentication::AuthenticationScopePolicy,
    buffer::encode_snapshot,
    operation::{
        CheckedResponseGuard, ContentTypePolicy, CostIntent, OperationId, OperationImpact,
        OperationMetadata, PermitContext, PreparedRequest, ProviderService, RequestBodySensitivity,
        RequestIdPolicy, RequestSemantics, ResponseBodyPolicy, ResponsePolicy, RetryEligibility,
    },
    transport::{
        HeaderName, MediaType, RawResponsePolicy, RequestHeader, RequestHeaders,
        ResponseMediaPolicy, StatusCode, TransportRequest,
    },
};
use cloud_sdk_sanitization::SecretBoxBytes;

impl Action {
    /// Required C13 approval category. Even POST queries require conservative
    /// mutation consent. Configuration replacement and suppression require
    /// destructive consent plus an independently satisfied remote check.
    #[must_use]
    pub fn risk(self) -> Risk {
        let d = self.descriptor();
        if d.method == Method::Get {
            Risk::BillableRead
        } else if d.method == Method::Delete
            || d.body == Body::Yaml
            || self == Self::ManagerSetSilence
        {
            Risk::BillableDestructive
        } else {
            Risk::BillableMutation
        }
    }

    pub(super) fn policy(self, destination: Destination<'_>) -> Result<OperationPolicy, Error> {
        let descriptor = self.descriptor();
        let (impact, semantics) = match self.risk() {
            Risk::BillableRead => (OperationImpact::ReadOnly, RequestSemantics::Safe),
            Risk::BillableMutation => (OperationImpact::Mutation, RequestSemantics::NonIdempotent),
            Risk::BillableDestructive => (
                OperationImpact::Destructive,
                RequestSemantics::NonIdempotent,
            ),
            _ => return Err(Error::Intent),
        };
        let metadata = OperationMetadata::new(
            impact,
            semantics,
            RetryEligibility::Never,
            CostIntent::MayIncurCost,
            RequestIdPolicy::Discard,
        )
        .map_err(|_| Error::Intent)?;
        let policy = OperationPolicy::new(
            destination.service(),
            OperationId::new(descriptor.operation).map_err(|_| Error::Intent)?,
            descriptor.method,
            metadata,
        );
        Ok(if impact == OperationImpact::Destructive {
            policy.require_remote_check()
        } else {
            policy
        })
    }
}

impl Prepared<'_> {
    pub(super) fn headers(&self) -> Result<[RequestHeader<'static>; 2], Error> {
        let accept = match self.action.descriptor().reply {
            Reply::RuleExport | Reply::ConfigExport => "application/yaml, text/yaml",
            Reply::Echo | Reply::Exposition => "text/plain",
            Reply::Accepted => "application/json, text/plain",
            _ => "application/json",
        };
        let first = RequestHeader::new("accept", accept).map_err(|_| Error::Invalid)?;
        Ok([
            first,
            match self.content_type() {
                Some(m) => RequestHeader::new("content-type", m).map_err(|_| Error::Invalid)?,
                None => first,
            },
        ])
    }

    pub(super) fn snapshot<'r>(
        &'r self,
        destination: Destination<'r>,
        auth: AuthenticationScopePolicy<'r>,
        headers: &'r [RequestHeader<'r>],
    ) -> Result<PreparedRequest<'r>, Error> {
        let d = self.action.descriptor();
        let policy = self.action.policy(destination)?;
        let fields = if self.content_type().is_some() {
            headers
        } else {
            headers.get(..1).ok_or(Error::Invalid)?
        };
        let wire = TransportRequest::new(d.method, self.route()?)
            .with_body(self.body())
            .with_headers(RequestHeaders::new(fields).map_err(|_| Error::Invalid)?);
        let allowed = response::media(d.reply);
        let (media, content, body) = if d.reply == Reply::Accepted {
            (
                ResponseMediaPolicy::Optional(allowed),
                ContentTypePolicy::Optional(allowed),
                ResponseBodyPolicy::Optional,
            )
        } else {
            let body = if d.reply == Reply::Exposition {
                ResponseBodyPolicy::Optional
            } else {
                ResponseBodyPolicy::Required
            };
            (
                ResponseMediaPolicy::Required(allowed),
                ContentTypePolicy::Required(allowed),
                body,
            )
        };
        let statuses: &'static [StatusCode] = match d.status {
            200 => &[StatusCode::OK],
            201 => &[StatusCode::CREATED],
            202 => &[StatusCode::ACCEPTED],
            _ => return Err(Error::Unsupported),
        };
        let limit = self.bounds.response_bytes;
        let success =
            ResponsePolicy::new(statuses, content, body, limit).map_err(|_| Error::Invalid)?;
        let raw = RawResponsePolicy::new(
            limit,
            limit.min(65_536),
            media,
            ResponseMediaPolicy::Optional(&[MediaType::JSON, MediaType::TEXT_PLAIN]),
            &[HeaderName::new("content-type").map_err(|_| Error::Media)?],
            1,
        )
        .map_err(|_| Error::Limit)?;
        let service = ProviderService::new(
            SCALEWAY_PROVIDER_ID,
            destination.service(),
            destination.policy(),
        );
        Ok(PreparedRequest::new(
            wire,
            service,
            policy.metadata(),
            success,
            auth,
            raw,
            RequestBodySensitivity::Sensitive,
        )
        .map_err(|_| Error::Intent)?
        .with_operation_id(policy.operation()))
    }

    pub(super) fn checked(&self, reply: CheckedResponseGuard<'_>) -> Result<Response, Error> {
        reply.decode_owned(|value| {
            if value.headers().len() > 1
                || value
                    .headers()
                    .iter()
                    .any(|h| !h.name().eq_ignore_ascii_case("content-type"))
            {
                return Err(Error::Media);
            }
            response::decode(
                self,
                value.status().get(),
                value.content_type().map(|m| m.as_str()),
                value.body(),
            )
        })
    }
}

impl Budget {
    pub(super) fn context(
        &self,
        nonce: u64,
        generation: u32,
        bounds: Bounds,
    ) -> Result<[u8; 44], Error> {
        let mut bytes = [0; 44];
        encode_snapshot(
            (self, nonce, generation, bounds),
            &mut bytes,
            Error::Limit,
            |(budget, nonce, generation, bounds), w| {
                w.bytes(b"CKP1")?;
                w.bytes(&nonce.to_be_bytes())?;
                w.bytes(&generation.to_be_bytes())?;
                w.bytes(&budget.max_delay_seconds.to_be_bytes())?;
                w.bytes(&budget.timeout_seconds.to_be_bytes())?;
                for n in [
                    bounds.request_bytes,
                    bounds.response_bytes,
                    bounds.items,
                    bounds.points,
                ] {
                    w.bytes(&u32::try_from(n).map_err(|_| Error::Limit)?.to_be_bytes())?;
                }
                w.bytes(&bounds.span_seconds.to_be_bytes())
            },
        )?;
        Ok(bytes)
    }

    pub(super) fn review<'a>(
        self,
        destination: Destination<'a>,
        prepared: PreparedRequest<'a>,
        context: &'a [u8; 44],
        digest: &'a mut [u8; 32],
    ) -> Result<ConfirmedPlan<'a>, Error> {
        let scope = WorkflowScope::from_destination(destination).map_err(Error::Workflow)?;
        let consent = Confirmation::new(
            scope,
            PermitContext::new(context).map_err(|_| Error::Intent)?,
            self.validity,
            self.approval,
            self.remote,
        );
        let review = self
            .action
            .policy(destination)?
            .bind(prepared)
            .map_err(Error::Workflow)?
            .confirm(consent)
            .map_err(Error::Workflow)?;
        let bytes = prepared
            .transport_request()
            .body()
            .len()
            .checked_add(32 * 1024)
            .ok_or(Error::Limit)?;
        let mut secret = SecretBoxBytes::try_zeroed(bytes, 262_144 + 32 * 1024)
            .map_err(|_| Error::Allocation)?;
        secret
            .with_secret_mut(|buf| review.digest(buf, digest, &PlanSha256))
            .map_err(|_| Error::Intent)
    }
}
