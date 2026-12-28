use super::{Bounds, Budget, Error, MEDIA, Prepared, Response, decode};
use crate::{
    SCALEWAY_PROVIDER_ID,
    endpoint::Destination,
    transfer::buffered::PlanSha256,
    workflow::{Confirmation, ConfirmedPlan, OperationPolicy, RemoteState, WorkflowScope},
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

const ALLOWED: &[MediaType<'static>] = match MediaType::new(MEDIA) {
    Ok(media) => &[media],
    Err(_) => &[], // Invalid empty sets are rejected by both policy constructors.
};

fn policy(destination: Destination<'_>) -> Result<OperationPolicy, Error> {
    let metadata = OperationMetadata::new(
        OperationImpact::Mutation,
        RequestSemantics::NonIdempotent,
        RetryEligibility::Never,
        CostIntent::MayIncurCost,
        RequestIdPolicy::Discard,
    )
    .map_err(|_| Error::Intent)?;
    Ok(OperationPolicy::new(
        destination.service(),
        OperationId::new("cockpit_metric_remote_read").map_err(|_| Error::Intent)?,
        Method::Post,
        metadata,
    ))
}

pub(super) fn headers() -> Result<[RequestHeader<'static>; 5], Error> {
    let header = |name, value| RequestHeader::new(name, value).map_err(|_| Error::Invalid);
    Ok([
        header("accept", MEDIA)?,
        header("accept-encoding", "snappy")?,
        header("content-type", MEDIA)?,
        header("content-encoding", "snappy")?,
        header("x-prometheus-remote-read-version", "0.1.0")?,
    ])
}

impl Prepared<'_> {
    pub(super) fn snapshot<'r>(
        &'r self,
        destination: Destination<'r>,
        auth: AuthenticationScopePolicy<'r>,
        headers: &'r [RequestHeader<'r>],
    ) -> Result<PreparedRequest<'r>, Error> {
        let policy = policy(destination)?;
        let wire = TransportRequest::new(Method::Post, Self::route()?)
            .with_body(self.body()?)
            .with_headers(RequestHeaders::new(headers).map_err(|_| Error::Invalid)?);
        let limit = self.bounds.response_bytes;
        let success = ResponsePolicy::new(
            &[StatusCode::OK],
            ContentTypePolicy::Required(ALLOWED),
            ResponseBodyPolicy::Required,
            limit,
        )
        .map_err(|_| Error::Invalid)?;
        let raw = RawResponsePolicy::new(
            limit,
            limit.min(65_536),
            ResponseMediaPolicy::Required(ALLOWED),
            ResponseMediaPolicy::Optional(&[MediaType::JSON, MediaType::TEXT_PLAIN]),
            &[
                HeaderName::new("content-type").map_err(|_| Error::Media)?,
                HeaderName::new("content-encoding").map_err(|_| Error::Media)?,
            ],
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
            let headers = value.headers();
            if !headers
                .get("content-type")
                .is_some_and(|h| h.value().eq_ignore_ascii_case(MEDIA.as_bytes()))
            {
                return Err(Error::Media);
            }
            if !headers
                .get("content-encoding")
                .is_some_and(|h| h.value().eq_ignore_ascii_case(b"snappy"))
            {
                return Err(Error::Encoding);
            }
            if headers.len() != 2 {
                return Err(Error::Response);
            }
            decode::block(self, value.body())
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
                w.bytes(b"CRR1")?;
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
            RemoteState::Unchecked,
        );
        let review = policy(destination)?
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
