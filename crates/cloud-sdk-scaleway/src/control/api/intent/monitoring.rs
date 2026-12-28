//! Cockpit management and separate experimental DataViz decisions.
//!
//! A review never selects a transport, visits a returned URL or proves IAM.
//! Leave credential handling and data-plane decisions separate from control.
use super::*;
use crate::control::{
    cockpit::v1::{global as g, regional as r},
    dataviz::v1alpha1::api as d,
};
use crate::endpoint::CockpitKind;
use crate::identity::{Region, ResourceId, ResourceName, Srn};
use crate::wire::{
    json::Kind,
    scalar::{Duration, Timestamp},
};

mod alerts;
mod common;
mod dataviz;
mod exports;
mod global;
mod review;
mod sources;
mod tokens;
mod urls;
mod usage;

use common::*;
pub use dataviz::Service;
pub use review::*;
pub use tokens::{Grant, Target};

#[derive(Clone, Copy)]
enum Group {
    Global,
    Alerts,
    Sources,
    Tokens,
    Exports,
    Usage,
    DataViz,
}

fn operation(spec: &Spec) -> Result<(Group, &'static str)> {
    if spec.owner != 64 {
        return Err(ContractError::Route);
    }
    let (api, op) = spec.key.rsplit_once('/').ok_or(ContractError::Route)?;
    let group = match (spec.service.as_str(), spec.version, api, op) {
        (
            "cockpit",
            ApiVersion::V1,
            "cockpit/v1/GlobalApi",
            "GetCurrentPlan"
            | "ListPlans"
            | "SelectPlan"
            | "GetGrafana"
            | "CreateGrafanaUser"
            | "ListGrafanaUsers"
            | "DeleteGrafanaUser"
            | "ResetGrafanaUserPassword"
            | "GetGrafanaProductDashboard"
            | "ListGrafanaProductDashboards"
            | "SyncGrafanaDataSources",
        ) => Group::Global,
        ("cockpit", ApiVersion::V1, "cockpit/v1/RegionalApi", op) => match op {
            "ListAlerts"
            | "GetAlertManager"
            | "EnableAlertManager"
            | "DisableAlertManager"
            | "EnableAlertRules"
            | "DisableAlertRules"
            | "EnableManagedAlerts"
            | "DisableManagedAlerts"
            | "CreateContactPoint"
            | "UpdateContactPoint"
            | "DeleteContactPoint"
            | "ListContactPoints"
            | "TriggerTestAlert"
            | "GetRulesCount" => Group::Alerts,
            "GetConfig" | "GetDataSource" | "CreateDataSource" | "UpdateDataSource"
            | "ListDataSources" | "DeleteDataSource" => Group::Sources,
            "GetToken" | "ListTokens" | "CreateToken" | "DeleteToken" => Group::Tokens,
            "CreateExporter" | "UpdateExporter" | "GetExporter" | "DeleteExporter"
            | "ListExporters" => Group::Exports,
            "GetUsageOverview" | "ListProducts" => Group::Usage,
            _ => return Err(ContractError::Route),
        },
        (
            "dataviz",
            ApiVersion::V1Alpha1,
            "dataviz/v1alpha1/Api",
            "ListVersions"
            | "ListNodeTypes"
            | "ListDeployments"
            | "CreateDeployment"
            | "GetDeployment"
            | "UpdateDeployment"
            | "UpgradeDeployment"
            | "DeleteDeployment"
            | "CreateEndpoint"
            | "DeleteEndpoint"
            | "ListUsers"
            | "CreateUser"
            | "UpdateUser"
            | "DeleteUser"
            | "ListCertificates"
            | "GetCertificate"
            | "CreateCertificate"
            | "DeleteCertificate"
            | "DownloadDeploymentCertificateAuthority",
        ) => Group::DataViz,
        _ => return Err(ContractError::Route),
    };
    Ok((group, op))
}

fn checked<'a>(s: Subject<'a>, spec: &Spec) -> Result<(Group, &'static str, Action<'a>)> {
    let (group, op) = operation(spec)?;
    let Approval::Monitoring(review) = s.intent.approval else {
        return Err(ContractError::Intent);
    };
    let legacy = matches!(
        op,
        "GetCurrentPlan"
            | "ListPlans"
            | "SelectPlan"
            | "CreateGrafanaUser"
            | "ListGrafanaUsers"
            | "DeleteGrafanaUser"
            | "ResetGrafanaUserPassword"
            | "EnableManagedAlerts"
            | "DisableManagedAlerts"
    );
    if !s.intent.sensitive
        || review.operation != spec.key
        || review.legacy != legacy
        || matches!(group, Group::DataViz) && !s.intent.experimental
    {
        return Err(ContractError::Intent);
    }
    if review.account != Some(s.account())
        || review.locality != Some(s.destination.locality())
        || s.account().project().is_none()
        || s.destination.service() != spec.service
        || !matches!(
            (group, s.destination.locality()),
            (Group::Global, Locality::Global)
                | (Group::DataViz, Locality::Regional(Region::FrPar))
                | (
                    Group::Alerts | Group::Sources | Group::Tokens | Group::Exports | Group::Usage,
                    Locality::Regional(_)
                )
        )
    {
        return Err(ContractError::Scope);
    }
    Ok((group, op, review.action.ok_or(ContractError::Intent)?))
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, _: Intent<'_>) -> Result<()> {
    let (group, op, a) = checked(s, spec)?;
    if spec.method == Method::Patch && !s.fields.iter().any(|f| f.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    for f in s.fields {
        let k = f.field.name;
        if matches!(f.part, Part::Null) && !(op == "UpdateExporter" && k == "description") {
            return Err(ContractError::Value);
        }
        match k {
            "deployment_id" | "certificate_id" | "endpoint_id" | "exporter_id"
            | "datasource_id" | "data_source_id" => {
                let v = f.part.text()?;
                uuid(v)?;
                same(v != project(s)?)?;
            }
            "name" | "dashboard_name" | "node_type" | "version" => label(f.part.text()?, 255)?,
            "tags" => {
                text_array(items(s, k)?, 64, 128)?;
            }
            _ => {}
        }
    }
    match group {
        Group::Global => global::request(s, op, a),
        Group::Alerts => alerts::request(s, op, a),
        Group::Sources => sources::request(s, op, a),
        Group::Exports => exports::request(s, op, a),
        Group::Tokens => tokens::request(s, op, a),
        Group::Usage => usage::request(s, op, a),
        Group::DataViz => dataviz::request(s, op, a),
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let (group, op, a) = checked(s, spec)?;
    scope(s, data)?;
    match group {
        Group::Global => global::response(s, op, data, a),
        Group::Alerts => alerts::response(s, op, data, a),
        Group::Sources => sources::response(s, op, data, a),
        Group::Exports => exports::response(s, op, data, a),
        Group::Tokens => tokens::response(s, op, data, a),
        Group::Usage => usage::response(s, op, data),
        Group::DataViz => dataviz::response(s, op, data, a),
    }
}
