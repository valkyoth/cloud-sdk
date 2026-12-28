//! One typed authorization, one blocking dispatch and a fixture-equivalent result check.

use super::Check;
use cloud_sdk::Method;
use cloud_sdk::authentication::BlockingAuthenticatedTransport;
use cloud_sdk::transport::{
    BoundTransport, DeliveryClassified, EndpointIdentity, EndpointScheme, StatusCode,
};
use cloud_sdk_sanitization::SecretBuffer;
use cloud_sdk_scaleway::control::edge_services::v1beta1::api::{ListNodes, ListNodesResponse};
use cloud_sdk_scaleway::control::execute::{
    Decision, PermitTimestamp, PlanStorage, Risk, WallClockTimestamp,
};
use cloud_sdk_scaleway::control::{ControlClient, ControlResponse, Intent, Operation, edge_route};
use cloud_sdk_scaleway::endpoint::{ControlPlane, Destination};
use cloud_sdk_scaleway::identity::{AccountScope, Locality};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub(super) const POLICY: &str = "qualification policy rejected";
pub(super) const FAILED: &str = "single read failed; stop and review";
pub(super) const BODY_CAP: usize = 524_288;
pub(super) const HEADER_CAP: usize = 8192;

pub(super) fn allowed(method: Method, target: &str, body: Option<&[u8]>) -> bool {
    method == Method::Get && target == "/edge-services/v1beta1/nodes" && body.is_none()
}

// Check the source binding before opening any credential, and again against the actual client.
pub(super) fn approved_route() -> Check<ControlPlane> {
    let route = edge_route().map_err(|_| POLICY)?;
    let destination = Destination::control(route, AccountScope::Unscoped).map_err(|_| POLICY)?;
    let identity = EndpointIdentity::new(EndpointScheme::Https, "api.scaleway.com", 443, "/")
        .map_err(|_| POLICY)?;
    if ListNodes::ID != "edge_services/v1beta1/Api/ListNodes"
        || ListNodes::EXPERIMENTAL
        || ListNodes::RISK != Risk::Read
        || ListNodes::route(Locality::Global).map_err(|_| POLICY)? != route
        || destination.identity() != identity
    {
        return Err(POLICY);
    }
    Ok(route)
}

pub(super) fn once<T>(client: &ControlClient<'_, T>) -> Check
where
    T: BoundTransport + BlockingAuthenticatedTransport,
    T::Error: DeliveryClassified,
{
    let expected =
        Destination::control(approved_route()?, AccountScope::Unscoped).map_err(|_| POLICY)?;
    if client.destination() != expected {
        return Err(POLICY);
    }
    let request = ListNodes::request().map_err(|_| POLICY)?;
    let prepared = client
        .prepare(&request, Intent::default())
        .map_err(|_| POLICY)?;
    if !prepared.inspect(allowed).map_err(|_| POLICY)? {
        return Err(POLICY);
    }
    let mut storage = PlanStorage::new();
    let mut reviewed = prepared
        .review(Decision::Read, &mut storage)
        .map_err(|_| POLICY)?;
    let mut bytes = vec![0; BODY_CAP];
    let mut retained = [0; HEADER_CAP];
    let mut body = SecretBuffer::new(&mut bytes);
    let mut headers = SecretBuffer::new(&mut retained);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| POLICY)?;
    let wall = WallClockTimestamp::new(now.as_secs());
    let start = Instant::now();
    let clock = || PermitTimestamp::from_seconds(start.elapsed().as_secs());
    let mut attempt = reviewed.authorize(clock()).map_err(|_| POLICY)?;
    let response = attempt
        .execute_blocking(
            client,
            &clock,
            wall,
            body.as_mut_slice(),
            headers.as_mut_slice(),
        )
        .map_err(|_| FAILED)?;
    compare(&response)
}

fn compare(response: &ControlResponse<ListNodes>) -> Check {
    // The Edge decoder already enforces exact top-level and item fields, IP
    // syntax, a numeric count and the node limit. No address leaves this scope.
    let metadata = response.metadata();
    let view = response.data().map_err(|_| FAILED)?;
    let nodes = view
        .get(ListNodesResponse::NODES)
        .and_then(|v| v.required())
        .map_err(|_| FAILED)?;
    let total = view
        .get(ListNodesResponse::TOTAL_COUNT)
        .and_then(|v| v.required())
        .map_err(|_| FAILED)?;
    if metadata.status != StatusCode::OK
        || metadata.retry_after.is_some()
        || response.page().is_some()
        || nodes.is_empty()
        || nodes.len() > 4096
        || usize::try_from(total) != Ok(nodes.len())
        || metadata.total_count.is_some_and(|n| n != total)
    {
        return Err(FAILED);
    }
    Ok(())
}
