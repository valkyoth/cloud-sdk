use super::{ControlClient, ControlError};
use crate::SCALEWAY_PROVIDER_ID;
use crate::endpoint::{ControlPlane, Destination, EndpointError};
use crate::identity::{AccountScope, ApiVersion, Locality, LocalityPolicy};
use alloc::vec::Vec;
use cloud_sdk::authentication::{
    AsyncAuthenticatedTransport, BlockingAuthenticatedTransport, LocalAsyncAuthenticatedTransport,
    MAX_SCOPE_VALUE_BYTES,
};
use cloud_sdk::operation::{
    ContentTypePolicy, CostIntent, OperationImpact, OperationMetadata, PreparedRequest,
    ProviderService, RequestBodySensitivity, RequestIdPolicy, RequestSemantics, ResponseBodyPolicy,
    ResponsePolicy, RetryEligibility,
};
use cloud_sdk::transport::{
    BoundTransport, HeaderName, MediaType, RawResponsePolicy, RequestTarget, ResponseMediaPolicy,
    StatusCode, TransportRequest,
};
use cloud_sdk::{Method, operation_id, service_id};
use core::net::IpAddr;

mod decode;

/// The unpaginated Edge Services v1beta1 node list, checked against total_count.
pub struct EdgeNodes(Vec<IpAddr>);

impl EdgeNodes {
    /// Returns every node in wire order. These are data, not transport destinations.
    #[must_use]
    pub fn addresses(&self) -> &[IpAddr] {
        &self.0
    }
}

impl core::fmt::Debug for EdgeNodes {
    fn fmt(&self, out: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        out.write_str("EdgeNodes([redacted])")
    }
}

/// Official global route for the Edge Services v1beta1 API.
pub fn edge_route() -> Result<ControlPlane, EndpointError> {
    ControlPlane::new(
        service_id!("edge-services"),
        ApiVersion::V1Beta1,
        Locality::Global,
        LocalityPolicy::Global,
    )
}

const MAX_BODY: usize = 524_288;
const MEDIA: &[MediaType<'static>] = &[MediaType::JSON];

fn prepare<'a>(destination: Destination<'a>, storage: &'a mut [u8]) -> Option<PreparedRequest<'a>> {
    let edge = Destination::control(edge_route().ok()?, AccountScope::Unscoped).ok()?;
    if destination != edge {
        return None;
    }
    let target = RequestTarget::new("/edge-services/v1beta1/nodes").ok()?;
    let request = TransportRequest::new(Method::Get, edge.bind(target).ok()?.target());
    let metadata = OperationMetadata::new(
        OperationImpact::ReadOnly,
        RequestSemantics::Safe,
        RetryEligibility::Never,
        CostIntent::NoKnownCost,
        RequestIdPolicy::Discard,
    )
    .ok()?;
    let response = ResponsePolicy::new(
        &[StatusCode::OK],
        ContentTypePolicy::Required(MEDIA),
        ResponseBodyPolicy::Required,
        MAX_BODY,
    )
    .ok()?;
    let raw = RawResponsePolicy::new(
        MAX_BODY,
        65_536,
        ResponseMediaPolicy::Required(MEDIA),
        ResponseMediaPolicy::Optional(MEDIA),
        &[HeaderName::new("content-type").ok()?],
        2,
    )
    .ok()?;
    Some(
        PreparedRequest::new(
            request,
            ProviderService::new(SCALEWAY_PROVIDER_ID, edge.service(), edge.policy()),
            metadata,
            response,
            edge.authentication(storage).ok()?.policy(),
            raw,
            RequestBodySensitivity::Public,
        )
        .ok()?
        .with_operation_id(operation_id!("edge_services_v1beta1_list_nodes")),
    )
}

impl<T: BoundTransport> ControlClient<'_, T> {
    /// Reads the complete Edge node address list once with unscoped account intent.
    /// No implicit pagination, redirects, or retries.
    pub fn list_edge_nodes(
        &self,
        body: &mut [u8],
        headers: &mut [u8],
    ) -> Result<EdgeNodes, ControlError<T::Error>>
    where
        T: BlockingAuthenticatedTransport,
    {
        let mut scratch = [0; MAX_SCOPE_VALUE_BYTES];
        let request = prepare(self.destination, &mut scratch).ok_or(ControlError::Preparation)?;
        request
            .execute_blocking(&self.transport, body, headers)
            .map_err(ControlError::Execution)?
            .decode_owned(|response| decode::nodes(response.body()))
    }

    /// Send-capable async equivalent of [`Self::list_edge_nodes`].
    pub async fn list_edge_nodes_async(
        &self,
        body: &mut [u8],
        headers: &mut [u8],
    ) -> Result<EdgeNodes, ControlError<T::Error>>
    where
        T: AsyncAuthenticatedTransport + Sync,
    {
        let mut scratch = [0; MAX_SCOPE_VALUE_BYTES];
        let request = prepare(self.destination, &mut scratch).ok_or(ControlError::Preparation)?;
        request
            .execute_async(&self.transport, body, headers)
            .await
            .map_err(ControlError::Execution)?
            .decode_owned(|response| decode::nodes(response.body()))
    }

    /// Executor-local equivalent of [`Self::list_edge_nodes`].
    pub async fn list_edge_nodes_local(
        &self,
        body: &mut [u8],
        headers: &mut [u8],
    ) -> Result<EdgeNodes, ControlError<T::Error>>
    where
        T: LocalAsyncAuthenticatedTransport,
    {
        let mut scratch = [0; MAX_SCOPE_VALUE_BYTES];
        let request = prepare(self.destination, &mut scratch).ok_or(ControlError::Preparation)?;
        request
            .execute_local_async(&self.transport, body, headers)
            .await
            .map_err(ControlError::Execution)?
            .decode_owned(|response| decode::nodes(response.body()))
    }
}
