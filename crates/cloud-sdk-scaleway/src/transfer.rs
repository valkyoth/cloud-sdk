//! One-shot authenticated handoff to trusted finite-transfer executors.
//!
//! The product owns the operation allowlist, challenge and permission checks,
//! payload semantics and cost approval. This boundary cannot grant them. It
//! does not discover credentials, follow URLs or replay requests. Use only a
//! trusted executor: it receives the protected credential at dispatch.
//!
//! This offline example separates the scope at token issuance from the scope
//! of the prepared request. The product layer is responsible for matching
//! the registry token's grants to the exact repository and action.
//!
//! ```
//! use cloud_sdk::{
//!     Method, authentication::{CredentialLifetime, CredentialTimestamp},
//!     operation::{ContentTypePolicy, CostIntent, OperationId, OperationImpact,
//!         OperationMetadata, PreparedRequest, ProviderService, RequestBodySensitivity,
//!         RequestIdPolicy, RequestSemantics, ResponseBodyPolicy, ResponsePolicy, RetryEligibility},
//!     transport::{MediaType, RawResponsePolicy, RequestTarget, ResponseMediaPolicy,
//!         StatusCode, StreamFraming, StreamKind, StreamLimits, StreamPolicy,
//!         StreamSinkMode, TransportRequest},
//! };
//! use cloud_sdk_scaleway::{
//!     SCALEWAY_PROVIDER_ID, credentials::{BearerToken, Credentials},
//!     endpoint::Destination, identity::{ProjectId, Region, ResourceName},
//!     transfer::{DataTransfer, TransferAuth},
//! };
//! # fn main() -> Result<(), Box<dyn core::error::Error>> {
//! let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
//! let namespace = ResourceName::new("example")?;
//! let configured = Destination::registry(project, Region::FrPar, namespace)?;
//! let mut assigned = [0; 512];
//! let scope = configured.authentication(&mut assigned)?.credential_scope()?;
//! let now = CredentialTimestamp::from_seconds(10);
//! let lifetime = CredentialLifetime::from_expires_in(now, 60, 5)?;
//! let mut input = *b"local-fixture";
//! let token = BearerToken::from_mut_bytes(&mut input)?;
//! let owner = Credentials::new(scope, token, Some(lifetime), now)?;
//! let snapshot = owner.snapshot(scope, now)?;
//!
//! let destination = Destination::registry(project, Region::FrPar, namespace)?;
//! let bound = destination.bind(RequestTarget::new("/v2/example/app/manifests/test")?)?;
//! let mut audience = [0; 512];
//! let auth = destination.authentication(&mut audience)?;
//! let service = ProviderService::new(SCALEWAY_PROVIDER_ID, destination.service(), destination.policy());
//! let metadata = OperationMetadata::new(OperationImpact::ReadOnly, RequestSemantics::Safe,
//!     RetryEligibility::Never, CostIntent::NoKnownCost, RequestIdPolicy::Discard)?;
//! let raw = RawResponsePolicy::new(1024, 256, ResponseMediaPolicy::Optional(&[MediaType::JSON]),
//!     ResponseMediaPolicy::Optional(&[MediaType::JSON]), &[], 0)?;
//! let response = ResponsePolicy::new(&[StatusCode::OK], ContentTypePolicy::Optional(&[MediaType::JSON]),
//!     ResponseBodyPolicy::Optional, 1024)?;
//! let prepared = PreparedRequest::new(TransportRequest::new(Method::Get, bound.target()), service,
//!     metadata, response, auth.policy(), raw, RequestBodySensitivity::Sensitive)?
//!     .with_operation_id(OperationId::new("example_registry_get")?);
//! let limits = StreamLimits::new(1024, 128, 64, 512, 2)?;
//! let policy = StreamPolicy::new(StreamKind::FiniteDownload, StreamFraming::ExecutorOwned,
//!     StreamSinkMode::Transactional, limits)?;
//! let call = DataTransfer::new(bound, prepared, policy, TransferAuth::registry_bearer(&snapshot))?;
//! assert_eq!(call.bound(), bound);
//! # Ok(())
//! # }
//! ```

use crate::{
    SCALEWAY_PROVIDER_ID,
    endpoint::{Audience, BoundTarget},
};
use cloud_sdk::{
    Method,
    authentication::MAX_SCOPE_VALUE_BYTES,
    operation::{
        ContentTypePolicy, PreparedRequest, ProviderService, RequestIdPolicy, ResponseBodyPolicy,
    },
    transport::{
        RequestQuery, ResponseMediaPolicy, StatusCode, StreamFraming, StreamKind, StreamPolicy,
        StreamSinkMode,
    },
};
use core::fmt;

mod auth;
#[cfg(any(feature = "queues", feature = "topics", feature = "cockpit"))]
pub(crate) mod buffered;
mod dispatch;
mod error;
mod execution;
mod wire;

pub use auth::{CockpitAuth, TransferAuth};
use dispatch::Direction;
#[cfg(feature = "registry")]
pub(crate) use dispatch::encode as encode_login;
pub use error::{DataError, DownloadFailure, TransferFailure, UploadFailure};

/// A checked data-plane request and a reference to one credential generation.
///
/// The request, bound target and stored credential scope must come from
/// independent policy decisions. Construction does not read secret material.
/// Execution consumes this handoff. A snapshot never follows a rotation.
pub struct DataTransfer<'a> {
    bound: BoundTarget<'a>,
    request: PreparedRequest<'a>,
    policy: StreamPolicy,
    direction: Direction,
    auth: TransferAuth<'a>,
}

impl<'a> DataTransfer<'a> {
    /// Validates the route, account, exact prepared policy and stream shape.
    ///
    /// Uploads use the complete buffered response policy. Download bodies use
    /// the transactional stream contract (full identity-coded HTTP 200);
    /// there is no buffered media decoder or response header retention. Both
    /// buffered success media policies must allow omitted Content-Type.
    /// A product requiring additional response metadata must not use this API.
    /// Requests marked as requiring separate provider evidence fail closed.
    pub fn new(
        bound: BoundTarget<'a>,
        request: PreparedRequest<'a>,
        policy: StreamPolicy,
        auth: TransferAuth<'a>,
    ) -> Result<Self, DataError> {
        Self::check_request(bound, request, &auth)?;
        let direction = check_policy(request, policy, auth.is_signed())?;
        Ok(Self {
            bound,
            request,
            policy,
            direction,
            auth,
        })
    }

    fn check_request(
        bound: BoundTarget<'a>,
        request: PreparedRequest<'a>,
        auth: &TransferAuth<'_>,
    ) -> Result<(), DataError> {
        let destination = bound.destination();
        let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
        let expected = destination
            .authentication(&mut audience)
            .map_err(DataError::Endpoint)?;
        let service = ProviderService::new(
            SCALEWAY_PROVIDER_ID,
            destination.service(),
            destination.policy(),
        );
        if destination.audience() == Audience::Control
            || destination.account().project().is_none()
            || request.operation_id().is_none()
            || request.authorization_evidence_required()
            || request.transport_request().target() != bound.target()
            || request.service() != service
            || request.authentication_policy() != expected.policy()
        {
            return Err(DataError::Operation);
        }
        auth.check(destination.audience(), request.transport_request().method())?;
        check_fields(request)
    }

    /// Returns the checked, non-authorizing route and target.
    #[must_use]
    pub const fn bound(&self) -> BoundTarget<'a> {
        self.bound
    }

    /// Returns the stream limits selected by the operation.
    #[must_use]
    pub const fn policy(&self) -> StreamPolicy {
        self.policy
    }
}

impl fmt::Debug for DataTransfer<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("DataTransfer([redacted])")
    }
}

fn check_fields(request: PreparedRequest<'_>) -> Result<(), DataError> {
    let request = request.transport_request();
    for field in request.headers().as_slice() {
        let name = field.name();
        if name.as_str().contains('_')
            || name.is_credential_extension()
            || [
                "cookie",
                "expect",
                "x-scope-orgid",
                "forwarded",
                "x-forwarded-host",
                "x-http-method-override",
                "x-original-url",
                "x-rewrite-url",
            ]
            .iter()
            .any(|key| name.eq_ignore_ascii_case(key))
            || (["content-encoding", "accept-encoding"]
                .iter()
                .any(|key| name.eq_ignore_ascii_case(key))
                && field.value().as_str() != "identity")
        {
            return Err(DataError::Field);
        }
    }
    if let RequestQuery::Canonical(query) = request.target().query()
        && query.pairs().any(|pair| {
            [
                "token",
                "access_token",
                "authorization",
                "x-amz-credential",
                "x-amz-signature",
                "x-amz-security-token",
                "x-auth-token",
                "x-token",
            ]
            .iter()
            .any(|key| pair.key().eq_ignore_ascii_case(key))
        })
    {
        return Err(DataError::Field);
    }
    Ok(())
}

fn check_policy(
    request: PreparedRequest<'_>,
    policy: StreamPolicy,
    signed: bool,
) -> Result<Direction, DataError> {
    let wire = request.transport_request();
    let response = request.response_policy();
    let headers = wire.headers();
    match (policy.kind(), policy.sink_mode()) {
        (StreamKind::FiniteUpload, StreamSinkMode::Direct) => {
            let StreamFraming::Declared(length) = policy.framing() else {
                return Err(DataError::Stream);
            };
            if !matches!(wire.method(), Method::Put | Method::Post | Method::Patch)
                || headers.get("content-type").is_none()
                || length == 0
            {
                return Err(DataError::Stream);
            }
            if wire.body().is_empty() && !signed {
                return Ok(Direction::External);
            }
            if u64::try_from(wire.body().len()) != Ok(length) {
                return Err(DataError::Stream);
            }
            Ok(Direction::PreparedBody)
        }
        (StreamKind::FiniteDownload, StreamSinkMode::Transactional) => {
            let valid = wire.method() == Method::Get
                && wire.body().is_empty()
                && headers.get("range").is_none()
                && headers.get("if-range").is_none()
                && request.metadata().request_id_policy() == RequestIdPolicy::Discard
                && response.success_statuses().contains(&StatusCode::OK)
                && match response.body_policy() {
                    ResponseBodyPolicy::Forbidden => false,
                    ResponseBodyPolicy::Required => {
                        matches!(policy.framing(), StreamFraming::Declared(1..))
                    }
                    ResponseBodyPolicy::Optional => true,
                }
                && matches!(
                    response.content_type_policy(),
                    ContentTypePolicy::Optional(_)
                )
                && matches!(
                    request.raw_response_policy().media_policy(StatusCode::OK),
                    ResponseMediaPolicy::Optional(_)
                )
                && u64::try_from(response.max_body_bytes())
                    .is_ok_and(|max| policy.limits().max_bytes() <= max);
            valid
                .then_some(Direction::Download)
                .ok_or(DataError::Stream)
        }
        _ => Err(DataError::Stream),
    }
}

#[cfg(test)]
mod tests;
