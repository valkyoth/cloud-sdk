//! Regional analytics management. No SQL, Spark sessions, workflow evaluation or endpoint discovery.
use super::*;
use crate::{
    identity::{Region, ResourceId, Srn},
    wire::{
        json::Kind as Json,
        scalar::{Duration, Timestamp},
    },
};

mod input;
pub mod lab;
pub mod orchestrator;
mod response;
pub mod warehouse;
use input::*;

/// One reviewed effect. This is separate from cost, destructive and exact-wire permits.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum Change<'a> {
    /// Data Warehouse v1beta1.
    Warehouse(warehouse::Action<'a>),
    /// Clusters for Apache Spark (Data Lab) v1beta1.
    Lab(lab::Action<'a>),
    /// Data Orchestrator v1alpha2.
    Workflow(orchestrator::Action<'a>),
}

/// A single scoped review, empty by default. Not a credential or proof of ownership.
#[derive(Clone, Copy, Default)]
pub struct Review<'a> {
    binding: Option<(ProjectId<'a>, Region, &'a Change<'a>)>,
}

impl<'a> Intent<'a> {
    /// Replace any previous product approval. Independently refresh ownership, state,
    /// dependencies and pricing before privately confirming the whole prepared request.
    pub const fn analytics(
        mut self,
        project: ProjectId<'a>,
        region: Region,
        change: &'a Change<'a>,
    ) -> Self {
        self.approval = Approval::Analytics(Review {
            binding: Some((project, region, change)),
        });
        self
    }
}

fn reviewed<'a>(s: Subject<'a>) -> Result<Change<'a>> {
    let Approval::Analytics(review) = s.intent.approval else {
        return Err(ContractError::Intent);
    };
    let (project, region, change) = review.binding.ok_or(ContractError::Intent)?;
    scope(s.account().project() == Some(project) && locality(s)? == region)?;
    Ok(*change)
}

enum Product {
    Warehouse,
    Lab,
    Workflow,
}

fn route(spec: &Spec) -> Result<(Product, &'static str)> {
    let (product, prefix) = match (spec.owner, spec.service.as_str(), spec.version) {
        (53, "datawarehouse", ApiVersion::V1Beta1) => {
            (Product::Warehouse, "datawarehouse/v1beta1/Api/")
        }
        (53, "datalab", ApiVersion::V1Beta1) => (Product::Lab, "datalab/v1beta1/Api/"),
        (53, "data-orchestrator", ApiVersion::V1Alpha2) => {
            (Product::Workflow, "data_orchestrator/v1alpha2/Api/")
        }
        _ => return Err(ContractError::Route),
    };
    Ok((
        product,
        spec.key.strip_prefix(prefix).ok_or(ContractError::Route)?,
    ))
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, _intent: Intent<'_>) -> Result<()> {
    let (product, op) = route(spec)?;
    locality(s)?;
    match op {
        "ListClusterVersions"
        | "ListNodeTypes"
        | "ListNotebookVersions"
        | "ListPresets"
        | "ListVersions" => scope(s.account() == AccountScope::Unscoped)?,
        "ListDeployments" | "ListDatalabs" | "ListWorkflowDefinitions" | "ListWorkflowRuns" => {
            // Never let an omitted filter widen a scoped traversal.
            if s.account().project().is_some() {
                required(s, "project_id")?;
            } else {
                required(s, "organization_id")?;
            }
        }
        _ => scope(s.account().project().is_some())?,
    }
    if spec.method == Method::Patch && !s.fields.iter().any(|a| a.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    fields(s)?;
    match product {
        Product::Warehouse => warehouse::request(s, op),
        Product::Lab => lab::request(s, op),
        Product::Workflow => orchestrator::request(s, op),
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let (product, op) = route(spec)?;
    response::protected(data)?;
    match product {
        Product::Warehouse => warehouse::response(s, op, data),
        Product::Lab => lab::response(s, op, data),
        Product::Workflow => orchestrator::response(s, op, data),
    }
}
