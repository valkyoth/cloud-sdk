//! Serverless control contracts. No invocation, image pull, code transfer or URL following.
use super::*;
use crate::identity::{Region, ResourceId, Srn};
use crate::wire::{
    json::Kind as Json,
    scalar::{Duration, Timestamp},
};
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};

mod archive;
mod containers;
mod environment;
mod functions;
mod hooks;
mod image;
mod jobs;
mod observe;
mod result;
mod review;
mod validate;
pub use containers::{ContainerChange, ContainerPolicy, Target, TriggerSource};
pub use jobs::{JobChange, JobPolicy, JobSecret, Mount, RunOutcome, RunState, Schedule};
pub use observe::Deployment;
pub use review::{
    Change, Environment, Events, Policy, Recipient, Redeploy, SecretEdit, ServerlessReview, Track,
    Workload,
};
use validate::*;

fn action(spec: &Spec) -> Result<(Track, &'static str)> {
    let (track, prefix) = match (spec.owner, spec.service.as_str(), spec.version) {
        (43, "functions", ApiVersion::V1Beta1) => (Track::FunctionsBeta1, "functions/v1beta1/Api/"),
        (44, "containers", ApiVersion::V1) => (Track::ContainersV1, "containers/v1/Api/"),
        (44, "containers", ApiVersion::V1Beta1) => {
            (Track::ContainersBeta1, "containers/v1beta1/Api/")
        }
        (45, "serverless-jobs", ApiVersion::V1Alpha1) => {
            (Track::JobsAlpha1, "serverless_jobs/v1alpha1/Api/")
        }
        (45, "serverless-jobs", ApiVersion::V1Alpha2) => {
            (Track::JobsAlpha2, "serverless_jobs/v1alpha2/Api/")
        }
        _ => return Err(ContractError::Route),
    };
    Ok((
        track,
        spec.key.strip_prefix(prefix).ok_or(ContractError::Route)?,
    ))
}

fn approval<'a>(s: Subject<'a>, track: Track) -> Result<&'a Change<'a>> {
    let Approval::Serverless(review) = s.intent.approval else {
        return Err(ContractError::Intent);
    };
    let (project, region, version, change) = review.binding.ok_or(ContractError::Intent)?;
    scope(s.account().project() == Some(project) && locality(s)? == region)?;
    confirm(version == track)?;
    Ok(change)
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, _intent: Intent<'_>) -> Result<()> {
    let (track, op) = action(spec)?;
    locality(s)?;
    if op == "ListFunctionRuntimes" && track == Track::FunctionsBeta1 {
        return scope(s.account() == AccountScope::Unscoped);
    }
    s.account().project().ok_or(ContractError::Scope)?;
    fields(s)?;
    if spec.method == Method::Patch && !s.fields.iter().any(|f| f.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    match track {
        Track::FunctionsBeta1 => functions::request(s, track, op),
        Track::ContainersV1 | Track::ContainersBeta1 => containers::request(s, track, op),
        Track::JobsAlpha1 | Track::JobsAlpha2 => jobs::request(s, track, op),
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let (track, op) = action(spec)?;
    match track {
        Track::FunctionsBeta1 => functions::response(s, track, op, data),
        Track::ContainersV1 | Track::ContainersBeta1 => containers::response(s, track, op, data),
        Track::JobsAlpha1 | Track::JobsAlpha2 => jobs::response(s, track, op, data),
    }
}
