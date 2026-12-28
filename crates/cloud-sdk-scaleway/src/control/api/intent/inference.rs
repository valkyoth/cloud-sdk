//! Dedicated model and deployment management, and global consumption policy.
//! Never selects an execution endpoint or runs a model.
use super::*;
use crate::control::generative_apis::v1::api as limits_api;
use crate::control::inference::v1::api;
use crate::identity::{Region, ResourceId, ResourceName, Srn};
use crate::wire::{json::Kind as Json, scalar::Timestamp};
use api::{Deployment, GetDeployment, GetModel};
use limits_api::{ListConsumptionLimits, SetConsumptionLimits};

#[path = "inference/catalog.rs"]
mod catalog;
#[path = "inference/certificate.rs"]
mod certificate;
#[path = "inference/checks.rs"]
mod checks;
#[path = "inference/deployments.rs"]
mod deployments;
#[path = "inference/endpoints.rs"]
mod endpoints;
#[path = "inference/limits.rs"]
mod limits;
#[path = "inference/models.rs"]
mod models;
#[path = "inference/review.rs"]
mod review;

use InferenceReview as Review;
use checks::*;
pub use review::{Acceptance, Capacity, Exposure, InferenceReview, SourceReview};

fn route(s: Subject<'_>, spec: &Spec) -> Result<()> {
    spec.verify(s.destination)?;
    if spec.owner != 71 || spec.version != ApiVersion::V1 {
        return Err(ContractError::Route);
    }
    let valid = match (spec.service.as_str(), s.destination.locality()) {
        ("generative-apis", Locality::Global) => matches!(
            spec.key,
            ListConsumptionLimits::ID | SetConsumptionLimits::ID
        ),
        ("inference", Locality::Regional(Region::FrPar)) => matches!(
            spec.key,
            api::ListNodeTypes::ID
                | api::ListModels::ID
                | GetModel::ID
                | api::GetModelEula::ID
                | api::CreateModel::ID
                | api::VerifyModel::ID
                | api::DeleteModel::ID
                | api::ListDeployments::ID
                | GetDeployment::ID
                | api::CreateDeployment::ID
                | api::UpdateDeployment::ID
                | api::DeleteDeployment::ID
                | api::GetDeploymentCertificate::ID
                | api::CreateEndpoint::ID
                | api::UpdateEndpoint::ID
                | api::DeleteEndpoint::ID
        ),
        _ => false,
    };
    valid.then_some(()).ok_or(ContractError::Route)
}

fn review(intent: Intent<'_>) -> Result<Review<'_>> {
    let Approval::Inference(decision) = intent.approval else {
        return Err(ContractError::Intent);
    };
    Ok(*decision)
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    route(s, spec)?;
    if spec.key == api::ListNodeTypes::ID {
        return Ok(());
    }
    if !intent.sensitive {
        return Err(ContractError::Intent);
    }
    if s.fields.iter().any(|f| matches!(f.part, Part::Null)) {
        return Err(ContractError::Value);
    }
    if spec.method == Method::Patch && !s.fields.iter().any(|f| f.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    if let Some(name) = s.get("name") {
        label(name.text()?)?;
    }
    if let Some(tags) = s.get("tags") {
        check_tags(array(tags)?, s.query("tags").is_some())?;
    }
    match spec.key {
        ListConsumptionLimits::ID | SetConsumptionLimits::ID => {
            return limits::request(s, spec.key);
        }
        api::ListDeployments::ID | api::ListModels::ID => return selection(s),
        _ => {
            project(s)?;
        }
    }
    match spec.key {
        GetModel::ID | GetDeployment::ID => Ok(()),
        api::GetModelEula::ID
        | api::CreateModel::ID
        | api::VerifyModel::ID
        | api::DeleteModel::ID => models::request(s, spec.key, review(intent)?),
        api::CreateDeployment::ID | api::UpdateDeployment::ID | api::DeleteDeployment::ID => {
            deployments::request(s, spec.key, review(intent)?)
        }
        api::GetDeploymentCertificate::ID
        | api::CreateEndpoint::ID
        | api::UpdateEndpoint::ID
        | api::DeleteEndpoint::ID => endpoints::request(s, spec.key, review(intent)?),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    route(s, spec)?;
    match spec.key {
        ListConsumptionLimits::ID | SetConsumptionLimits::ID => limits::response(s, spec.key, data),
        api::ListNodeTypes::ID => catalog::nodes(s, data),
        api::ListModels::ID => {
            for item in page(s, data, "models", Some("id"))? {
                models::validate(s, item)?;
            }
            Ok(())
        }
        api::ListDeployments::ID => {
            for item in page(s, data, "deployments", Some("id"))? {
                deployments::validate(s, item)?;
            }
            Ok(())
        }
        GetModel::ID | api::CreateModel::ID | api::GetModelEula::ID | api::VerifyModel::ID => {
            models::response(s, spec.key, data)
        }
        GetDeployment::ID
        | api::CreateDeployment::ID
        | api::UpdateDeployment::ID
        | api::DeleteDeployment::ID => deployments::response(s, spec.key, data),
        api::GetDeploymentCertificate::ID => certificate::check(data),
        api::CreateEndpoint::ID | api::UpdateEndpoint::ID => endpoints::response(s, spec.key, data),
        // The two 204 operations must never reach JSON validation.
        _ => Err(ContractError::Route),
    }
}
