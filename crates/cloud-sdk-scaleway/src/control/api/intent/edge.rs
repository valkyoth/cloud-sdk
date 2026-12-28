//! Project-bound Edge Services v1beta1 contracts.

use super::*;
use crate::identity::{BucketName, Region, ResourceId, Zone};
use crate::wire::{json::Kind as Json, scalar::Duration};

mod approval;
mod config;
mod observe;
mod origin;
mod result;
mod routing;
mod validate;

pub use approval::{
    EdgeBalancer, EdgeCertificate, EdgeChange, EdgeConfig, EdgeOrigin, EdgePosition, EdgeReview,
    EdgeRule, EdgeStage,
};
pub use observe::{EdgeDeployment, EdgePurgeState};
use validate::*;

fn action(spec: &Spec) -> Result<&'static str> {
    if spec.service.as_str() != "edge-services" || spec.version != ApiVersion::V1Beta1 {
        return Err(ContractError::Route);
    }
    spec.key
        .strip_prefix("edge_services/v1beta1/Api/")
        .ok_or(ContractError::Route)
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let op = action(spec)?;
    if matches!(op, "ListNodes" | "ListPlans") {
        return exact(s.account() == AccountScope::Unscoped);
    }
    let project = s.account().project().ok_or(ContractError::Scope)?;
    if matches!(
        op,
        "ListPipelines"
            | "ListPipelinesWithStages"
            | "ListPurgeRequests"
            | "ListVPCEndpoints"
            | "SearchRouteRules"
            | "SearchBackendStages"
            | "SearchWafStages"
    ) {
        required(s, "project_id")?;
    }
    check_fields(s)?;
    if spec.method == Method::Patch && !s.fields.iter().any(|f| f.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    if spec.method == Method::Get {
        return match op {
            "ListBackendStages" | "SearchBackendStages" => origin::filters(s),
            "ListDNSStages" => optional(s, "fqdn")?.map(domain).transpose().map(|_| ()),
            "ListTLSStages" => optional(s, "secret_region")?
                .map(region)
                .transpose()
                .map(|_| ()),
            "GetBackendStage"
            | "GetBilling"
            | "GetCacheStage"
            | "GetCurrentPlan"
            | "GetDNSStage"
            | "GetPipeline"
            | "GetPurgeRequest"
            | "GetRouteStage"
            | "GetTLSStage"
            | "GetVPCEndpoint"
            | "GetWafStage"
            | "ListCacheStages"
            | "ListHeadStages"
            | "ListPipelines"
            | "ListPipelinesWithStages"
            | "ListPurgeRequests"
            | "ListRouteRules"
            | "ListRouteStages"
            | "ListVPCEndpoints"
            | "ListWafStages"
            | "SearchRouteRules"
            | "SearchWafStages" => Ok(()),
            _ => Err(ContractError::Route),
        };
    }
    let Approval::Edge(review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    let (reviewed, change) = review.evidence.ok_or(ContractError::Intent)?;
    exact(project == reviewed)?;
    match (op, *change) {
        ("CreatePipeline", EdgeChange::CreatePipeline(name)) => {
            confirm(required(s, "name")? == name)
        }
        ("UpdatePipeline", EdgeChange::UpdatePipeline(id))
        | ("DeletePipeline", EdgeChange::DeletePipeline(id)) => target(s, "pipeline_id", id),
        ("SelectPlan", EdgeChange::SelectPlan(plan)) => {
            plan_name(required(s, "plan_name")?)?;
            confirm(required(s, "plan_name")? == plan)
        }
        ("DeleteCurrentPlan", EdgeChange::DeleteCurrentPlan) => Ok(()),
        ("CreateVPCEndpoint", EdgeChange::CreateEndpoint(network, location)) => {
            target(s, "private_network_id", network)?;
            confirm(required(s, "region")? == location.as_str())
        }
        ("DeleteVPCEndpoint", EdgeChange::DeleteEndpoint(id)) => target(s, "vpc_endpoint_id", id),
        ("SetPipelineVPCEndpoints", EdgeChange::SetEndpoints(pipeline, ids)) => {
            if ids.is_empty() {
                return Err(ContractError::Combination);
            }
            endpoints(s, pipeline, ids)
        }
        ("SetPipelineVPCEndpoints", EdgeChange::ClearEndpoints(pipeline)) => {
            endpoints(s, pipeline, &[])
        }
        ("CheckDomain" | "CheckPEMChain" | "CheckLBOrigin", _) => origin::check(s, op, *change),
        ("SetRouteRules" | "AddRouteRules" | "CreatePurgeRequest" | "SetHeadStage", _) => {
            routing::check(s, op, *change)
        }
        _ => config::check(s, op, *change),
    }
}

fn endpoints(s: Subject<'_>, pipeline: ResourceId<'_>, ids: &[ResourceId<'_>]) -> Result<()> {
    target(s, "pipeline_id", pipeline)?;
    let requested = items(s, "vpc_endpoint_ids")?;
    distinct(requested, 256, id)?;
    confirm(requested.len() == ids.len())?;
    for (part, expected) in requested.iter().zip(ids) {
        confirm(part.text()? == expected.as_str())?;
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    result::check(s, action(spec)?, data)
}
