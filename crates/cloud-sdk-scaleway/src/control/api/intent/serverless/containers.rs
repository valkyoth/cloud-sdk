use super::*;
mod ca;
mod config;
mod probes;
mod review;
mod trigger;
pub use review::{ContainerChange, ContainerPolicy, Target, TriggerSource};

fn decision<'a>(s: Subject<'a>, track: Track) -> Result<ContainerChange<'a>> {
    match approval(s, track)? {
        Change::Container(review) => Ok(*review),
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn request(s: Subject<'_>, track: Track, op: &str) -> Result<()> {
    let ga = track == Track::ContainersV1;
    match op {
        "ListContainers" | "ListDomains" | "ListTriggers" if ga => {
            required(s, "project_id")?;
            if let Some(kind) = optional(s, "trigger_type")? {
                valid(matches!(kind, "sqs" | "nats" | "cron"))?;
            }
            return Ok(());
        }
        "GetPrivateEndpointCertificateAuthority" | "GetTrigger" if ga => return Ok(()),
        "CreateTrigger" | "UpdateTrigger" if ga => return trigger::check(s, decision(s, track)?),
        "UpdateDomain" if ga => {
            return match decision(s, track)? {
                ContainerChange::UpdateDomain(id) => target(s, "domain_id", id),
                _ => Err(ContractError::Intent),
            };
        }
        "ListContainers" | "GetContainer" => return Ok(()),
        "CreateContainer" | "UpdateContainer" | "DeleteContainer" => {}
        "DeployContainer" if !ga => {}
        "RedeployContainer" if ga => {}
        "ListNamespaces" | "GetNamespace" | "CreateNamespace" | "UpdateNamespace"
        | "DeleteNamespace" | "GetDomain" | "CreateDomain" | "DeleteDomain" | "DeleteTrigger" => {
            return hooks::request(s, track, op, "container_id");
        }
        _ if !ga => return hooks::request(s, track, op, "container_id"),
        _ => return Err(ContractError::Route),
    }
    match (op, decision(s, track)?) {
        ("CreateContainer", ContainerChange::Create(id, name, policy)) => {
            target(s, "namespace_id", id)?;
            confirm(required(s, "name")? == name)?;
            config::check(s, ga, policy, true)
        }
        ("UpdateContainer", ContainerChange::Update(existing, policy)) => {
            functions::workload(s, "container_id", existing)?;
            // The deprecated beta switch cannot prevent an update from deploying.
            if flag(s, "redeploy")? == Some(false) {
                return Err(ContractError::Combination);
            }
            config::check(s, ga, policy, false)
        }
        ("DeployContainer" | "RedeployContainer", ContainerChange::Rollout(existing, image)) => {
            functions::workload(s, "container_id", existing)?;
            image::reference(s, image)
        }
        ("DeleteContainer", ContainerChange::Delete(existing)) => {
            functions::workload(s, "container_id", existing)
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn response(s: Subject<'_>, track: Track, op: &str, data: &Value) -> Result<()> {
    let ga = track == Track::ContainersV1;
    match op {
        "ListContainers" => result::page(data, "containers", |v| container(s, v, ga)),
        "CreateContainer" | "GetContainer" => container(s, data, ga),
        "DeployContainer" if !ga => modified(s, track, data),
        "RedeployContainer" if ga => modified(s, track, data),
        "UpdateContainer" | "DeleteContainer" => modified(s, track, data),
        "GetPrivateEndpointCertificateAuthority" if ga => ca::check(data),
        "ListTriggers" if ga => {
            result::page(data, "triggers", |item| trigger::response(s, item, None))
        }
        "CreateTrigger" | "UpdateTrigger" if ga => {
            trigger::response(s, data, Some(decision(s, track)?))
        }
        "GetTrigger" | "DeleteTrigger" if ga => trigger::response(s, data, None),
        "UpdateDomain" if ga => {
            hooks::domain(s, data, "container_id")?;
            result::list_text(s, data, "tags")
        }
        "ListNamespaces" | "GetNamespace" | "CreateNamespace" | "UpdateNamespace"
        | "DeleteNamespace" | "ListDomains" | "GetDomain" | "CreateDomain" | "DeleteDomain" => {
            hooks::response(s, track, op, data, "container_id")
        }
        _ if !ga => hooks::response(s, track, op, data, "container_id"),
        _ => Err(ContractError::Route),
    }
}

fn modified(s: Subject<'_>, track: Track, data: &Value) -> Result<()> {
    let ga = track == Track::ContainersV1;
    container(s, data, ga)?;
    let reviewed = match decision(s, track)? {
        ContainerChange::Rollout(existing, reference) => {
            equal(data.required(image_field(ga))?, reference)?;
            existing
        }
        ContainerChange::Update(existing, _) | ContainerChange::Delete(existing) => existing,
        _ => return Err(ContractError::Intent),
    };
    equal(data.required("namespace_id")?, reviewed.namespace.as_str())
}

fn image_field(ga: bool) -> &'static str {
    if ga { "image" } else { "registry_image" }
}

fn container(s: Subject<'_>, data: &Value, ga: bool) -> Result<()> {
    result::entity(s, data, "container_id", "containers")?;
    result::parent(s, data, "namespace_id")?;
    result::name_field(s, data)?;
    let state = result::state(data)?;
    data.required(image_field(ga))?
        .with_text(|v| image::reference(s, v))??;
    result::returned(s, data, image_field(ga))?;
    config::response(s, data, ga, state)
}
