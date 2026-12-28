use super::{Call, MAX_BODY_BYTES, MAX_ERROR_BYTES, PlanError, Risk, Success};
use crate::SCALEWAY_PROVIDER_ID;
use crate::endpoint::{Audience, CONTROL_HOST};
use crate::workflow::{BoundOperation, OperationPolicy};
use cloud_sdk::Method;
use cloud_sdk::operation::{
    ContentTypePolicy, CostIntent, OperationImpact, OperationMetadata, PreparedRequest,
    ProviderService, RequestBodySensitivity, RequestIdPolicy, RequestSemantics, ResponseBodyPolicy,
    ResponsePolicy, RetryEligibility,
};
use cloud_sdk::transport::{
    ContentType, HeaderName, MediaType, RawResponsePolicy, RequestHeader, RequestHeaders,
    ResponseMediaPolicy, StatusCode, TransportRequest,
};

const JSON: &[MediaType<'static>] = &[MediaType::JSON];
const BINARY: &[MediaType<'static>] = &[MediaType::TEXT_PLAIN, MediaType::OCTET_STREAM];
const OK: StatusCode = StatusCode::OK;
const CREATED: StatusCode = StatusCode::CREATED;
const EMPTY: StatusCode = StatusCode::NO_CONTENT;

impl Success {
    fn policies(self) -> Result<(ResponsePolicy, RawResponsePolicy<'static>), PlanError> {
        let statuses: &'static [_] = match self {
            Self::Json200 | Self::Binary200 => &[OK],
            Self::Json201 => &[CREATED],
            Self::Empty204 => &[EMPTY],
            Self::Json2xx => &[OK, CREATED],
            // A 202 is incomplete. Keep it outside checked successes so a
            // permit enters reconciliation rather than the applied state.
            Self::Empty2xx => &[OK, EMPTY],
        };
        // Raw admission covers *all* 2xx, including a bodyless 202 with no
        // Content-Type. Final successes still require their exact media.
        let (media, raw_media, body, limit) = match self {
            Self::Json200 | Self::Json201 | Self::Json2xx => (
                ContentTypePolicy::Required(JSON),
                ResponseMediaPolicy::Optional(JSON),
                ResponseBodyPolicy::Required,
                MAX_BODY_BYTES,
            ),
            Self::Binary200 => (
                ContentTypePolicy::Required(BINARY),
                ResponseMediaPolicy::Optional(BINARY),
                ResponseBodyPolicy::Optional,
                MAX_BODY_BYTES,
            ),
            Self::Empty204 | Self::Empty2xx => (
                ContentTypePolicy::Forbidden,
                ResponseMediaPolicy::Forbidden,
                ResponseBodyPolicy::Forbidden,
                0,
            ),
        };
        let checked =
            ResponsePolicy::new(statuses, media, body, limit).map_err(|_| PlanError::Policy)?;
        let header = |name| HeaderName::new(name).map_err(|_| PlanError::Policy);
        let retained = [
            header("content-type")?,
            header("x-request-id")?,
            header("x-total-count")?,
            header("retry-after")?,
            header("link")?,
            header("location")?,
        ];
        let raw = RawResponsePolicy::new(
            limit,
            MAX_ERROR_BYTES,
            raw_media,
            ResponseMediaPolicy::Optional(JSON),
            &retained,
            2,
        )
        .map_err(|_| PlanError::Policy)?;
        Ok((checked, raw))
    }
}

#[cfg(test)]
#[test]
fn bodyless_acknowledgement_reaches_status_classification_without_weakening_success() {
    use super::tests::ok;
    for (profile, types) in [
        (Success::Json200, JSON),
        (Success::Json201, JSON),
        (Success::Json2xx, JSON),
        (Success::Binary200, BINARY),
    ] {
        let (checked, raw) = ok(profile.policies());
        assert_eq!(
            raw.media_policy(StatusCode::ACCEPTED),
            ResponseMediaPolicy::Optional(types)
        );
        assert!(raw.admits_header("content-type"));
        assert!(!checked.success_statuses().contains(&StatusCode::ACCEPTED));
        assert_eq!(
            checked.content_type_policy(),
            ContentTypePolicy::Required(types)
        );
    }
}

fn metadata(risk: Risk) -> Result<OperationMetadata, PlanError> {
    use CostIntent::{MayIncurCost, NoKnownCost};
    use OperationImpact::{Destructive, Mutation, ReadOnly};
    let (impact, cost) = match risk {
        Risk::Read => (ReadOnly, NoKnownCost),
        Risk::Mutation => (Mutation, NoKnownCost),
        Risk::Destructive => (Destructive, NoKnownCost),
        Risk::BillableRead => (ReadOnly, MayIncurCost),
        Risk::BillableMutation => (Mutation, MayIncurCost),
        Risk::BillableDestructive => (Destructive, MayIncurCost),
    };
    // Never infer replay safety from a product name, method or error code.
    let semantics = if impact == ReadOnly {
        RequestSemantics::Safe
    } else {
        RequestSemantics::NonIdempotent
    };
    OperationMetadata::new(
        impact,
        semantics,
        RetryEligibility::Never,
        cost,
        RequestIdPolicy::Protected,
    )
    .map_err(|_| PlanError::Policy)
}

impl<'a> Call<'a> {
    pub(super) fn bind(
        &self,
        audience: &'a mut [u8],
        headers: &'a mut [RequestHeader<'static>; 2],
    ) -> Result<BoundOperation<'a>, PlanError> {
        let destination = self.destination;
        if destination.audience() != Audience::Control
            || destination.identity().host() != CONTROL_HOST
        {
            return Err(PlanError::Policy);
        }
        let target = destination.bind(self.target)?.target();
        let mut request = TransportRequest::new(self.method, target);
        if !matches!(
            self.method,
            Method::Get | Method::Post | Method::Put | Method::Patch | Method::Delete
        ) || (self.method == Method::Get && self.body.is_some())
            || (self.binary && (self.body.is_none() || self.method != Method::Patch))
        {
            return Err(PlanError::Policy);
        }
        let accept = RequestHeader::accept(if self.success == Success::Binary200 {
            MediaType::TEXT_PLAIN
        } else {
            MediaType::JSON
        });
        let (count, sensitivity) = if let Some(bytes) = self.body {
            if bytes.len() > MAX_BODY_BYTES {
                return Err(PlanError::Limit);
            }
            // Presence, not length, owns the media header and fingerprint.
            let content = RequestHeader::content_type(if self.binary {
                ContentType::new(MediaType::OCTET_STREAM.as_str()).map_err(|_| PlanError::Policy)?
            } else {
                ContentType::JSON
            });
            *headers = [accept, content];
            request = request.with_body(bytes);
            (2, RequestBodySensitivity::Sensitive)
        } else {
            *headers = [accept; 2];
            (1, RequestBodySensitivity::Public)
        };
        let entries = headers.get(..count).ok_or(PlanError::Policy)?;
        let headers = RequestHeaders::new(entries).map_err(|_| PlanError::Policy)?;
        let metadata = metadata(self.risk)?;
        let (checked, raw) = self.success.policies()?;
        let prepared = PreparedRequest::new(
            request.with_headers(headers),
            ProviderService::new(
                SCALEWAY_PROVIDER_ID,
                destination.service(),
                destination.policy(),
            ),
            metadata,
            checked,
            destination.authentication(audience)?.policy(),
            raw,
            sensitivity,
        )
        .map_err(|_| PlanError::Policy)?
        .with_operation_id(self.operation);
        let mut operation =
            OperationPolicy::new(destination.service(), self.operation, self.method, metadata);
        if self.precondition {
            operation = operation.require_remote_check();
        }
        Ok(operation.bind(prepared)?)
    }
}
