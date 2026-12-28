//! Data Warehouse for ClickHouse v1beta1. These APIs manage deployments, not SQL sessions.
use super::*;

mod access;
mod certificate;
mod deployment;
mod endpoints;
mod review;
pub use review::{Action, Existing, Exposure, Sizing, State};

fn decision(s: Subject<'_>) -> Result<Action<'_>> {
    match reviewed(s)? {
        Change::Warehouse(action) => Ok(action),
        _ => Err(ContractError::Intent),
    }
}
pub(super) fn request(s: Subject<'_>, op: &str) -> Result<()> {
    match op {
        "GetDeploymentCertificate"
        | "GetDeployment"
        | "ListDeployments"
        | "ListPresets"
        | "ListDatabases"
        | "ListUsers" => Ok(()),
        "ListVersions" => optional(s, "version")?
            .map(deployment::version)
            .transpose()
            .map(|_| ()),
        "CreateDeployment" | "UpdateDeployment" | "StartDeployment" | "StopDeployment"
        | "DeleteDeployment" => deployment::request(s, op, decision(s)?),
        "CreateDatabase" | "DeleteDatabase" | "CreateUser" | "UpdateUser" | "DeleteUser" => {
            access::request(s, op, decision(s)?)
        }
        "CreateEndpoint" | "DeleteEndpoint" => endpoints::request(s, op, decision(s)?),
        _ => Err(ContractError::Route),
    }
}
pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        "GetDeploymentCertificate" => certificate::check(data),
        "ListDeployments" => response::page(data, "deployments", "id", |item| {
            deployment::response(s, item, None)
        }),
        "GetDeployment" => deployment::response(s, data, None),
        "CreateDeployment" | "UpdateDeployment" | "StartDeployment" | "StopDeployment"
        | "DeleteDeployment" => deployment::response(s, data, Some(decision(s)?)),
        "CreateEndpoint" => endpoints::created(s, data, decision(s)?),
        "ListDatabases" => response::page(data, "databases", "name", |item| {
            access::response(s, item, false)
        }),
        "CreateDatabase" => access::response(s, data, false),
        "ListUsers" => response::page(data, "users", "name", |item| {
            access::response(s, item, true)
        }),
        "CreateUser" | "UpdateUser" => access::response(s, data, true),
        "ListPresets" => response::page(data, "presets", "name", deployment::preset),
        "ListVersions" => response::page(data, "versions", "version", |item| {
            item.required("version")?.with_text(deployment::version)??;
            response::returned(s, item, "version")
        }),
        _ => Err(ContractError::Route),
    }
}
