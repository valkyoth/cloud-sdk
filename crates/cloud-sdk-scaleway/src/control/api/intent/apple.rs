//! Apple silicon v1alpha1 control plane. No remote login or runner client.

use super::*;
use crate::identity::{ResourceId, ResourceName, Srn, Zone};
use crate::wire::{
    json::Kind as Json,
    scalar::{Duration, Timestamp},
};
use apple_silicon::v1alpha1::api::{GetOS, GetServer, GetServerType, Server};
use core::net::Ipv4Addr;

mod catalog;
mod lease;
mod network;
mod review;
mod runners;
mod servers;

use AppleEffect as Effect;
pub use lease::{AppleCommitment, AppleLease, ApplePrice};
pub use review::{AppleEffect, AppleReview};

fn operation(spec: &Spec) -> Result<&'static str> {
    if spec.owner != 41
        || spec.service.as_str() != "apple-silicon"
        || spec.version != ApiVersion::V1Alpha1
    {
        return Err(ContractError::Route);
    }
    let (api, action) = spec.key.rsplit_once('/').ok_or(ContractError::Route)?;
    let expected = match action {
        "ListServerPrivateNetworks"
        | "GetServerPrivateNetwork"
        | "AddServerPrivateNetwork"
        | "DeleteServerPrivateNetwork"
        | "SetServerPrivateNetworks" => "apple_silicon/v1alpha1/PrivateNetworkApi",
        _ => "apple_silicon/v1alpha1/Api",
    };
    (api == expected)
        .then_some(action)
        .ok_or(ContractError::Route)
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let action = operation(spec)?;
    for item in s.fields {
        let field = item.field.name;
        if matches!(item.part, Part::Null) {
            // No PATCH field in this interface documents null as a reset.
            // In particular a null OS must not silently select the default.
            return Err(ContractError::Value);
        }
        match field {
            "server_type" | "type" => sku(item.part.text()?)?,
            "name" => name(item.part.text()?)?,
            _ if field.ends_with("_id") => id(item.part.text()?)?,
            _ => {}
        }
    }
    match action {
        "GetServerType" | "ListServerTypes" | "GetOS" | "ListOS" => return Ok(()),
        "ListServers" | "ListRunners" | "ListServerPrivateNetworks" => {
            if s.account().project().is_some() {
                text(s, "project_id").map_err(|_| ContractError::Scope)?;
            } else if s.account().organization().is_none() || s.query("organization_id").is_none() {
                return Err(ContractError::Scope);
            }
            if let Some(Part::Array(ips)) = s.query("ipam_ip_ids") {
                if ips.is_empty() {
                    return Err(ContractError::Missing);
                }
                validate_ids(ips)?;
            }
            return Ok(());
        }
        _ => {
            project(s)?;
        }
    }
    match action {
        "GetServer" | "GetRunner" | "GetConnectivityDiagnostic" | "GetServerPrivateNetwork" => {
            Ok(())
        }
        "GetUserConfiguration" => {
            review::checked(s, spec, intent)?.require(Effect::LocalConfiguration)
        }
        "CreateServer"
        | "BatchCreateServers"
        | "UpdateServer"
        | "DeleteServer"
        | "RebootServer"
        | "ReinstallServer"
        | "StartConnectivityDiagnostic" => {
            servers::request(s, action, review::checked(s, spec, intent)?)
        }
        "CreateRunner" | "UpdateRunner" | "DeleteRunner" | "UpdateRunnerConfigurationStatus" => {
            runners::request(s, action, review::checked(s, spec, intent)?)
        }
        "AddServerPrivateNetwork" | "DeleteServerPrivateNetwork" | "SetServerPrivateNetworks" => {
            network::request(s, action, review::checked(s, spec, intent)?)
        }
        _ => Err(ContractError::Route),
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let action = operation(spec)?;
    match action {
        "GetServerType" | "ListServerTypes" | "GetOS" | "ListOS" => {
            catalog::response(s, action, data)
        }
        "ListServers"
        | "GetServer"
        | "CreateServer"
        | "BatchCreateServers"
        | "UpdateServer"
        | "RebootServer"
        | "ReinstallServer"
        | "StartConnectivityDiagnostic"
        | "GetConnectivityDiagnostic" => servers::response(s, spec, action, data),
        "ListRunners"
        | "GetRunner"
        | "CreateRunner"
        | "UpdateRunner"
        | "GetUserConfiguration"
        | "UpdateRunnerConfigurationStatus" => runners::response(s, action, data),
        "GetServerPrivateNetwork"
        | "ListServerPrivateNetworks"
        | "AddServerPrivateNetwork"
        | "SetServerPrivateNetworks" => network::response(s, action, data),
        _ => Err(ContractError::Route),
    }
}

fn project(s: Subject<'_>) -> Result<&str> {
    s.account()
        .project()
        .map(ProjectId::as_str)
        .ok_or(ContractError::Scope)
}

fn zone(s: Subject<'_>) -> Result<Zone> {
    match s.destination.locality() {
        Locality::Zonal(z) => Ok(z),
        _ => Err(ContractError::Route),
    }
}

fn id(value: &str) -> Result<()> {
    ResourceId::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn sku(value: &str) -> Result<()> {
    ResourceName::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn name(value: &str) -> Result<()> {
    if value.trim().is_empty() || value.contains(char::is_control) || value.len() > 1024 {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn text<'a>(s: Subject<'a>, field: &str) -> Result<&'a str> {
    s.get(field).ok_or(ContractError::Missing)?.text()
}

fn object<'a>(part: &'a Part<'a>) -> Result<&'a [Assigned<'a>]> {
    match part {
        Part::Object(fields) => Ok(fields),
        _ => Err(ContractError::Value),
    }
}

fn body<'a>(fields: &'a [Assigned<'a>], field: &str) -> Option<&'a Part<'a>> {
    input::find(fields, Location::Body, field)
}

fn required<'a>(fields: &'a [Assigned<'a>], field: &str) -> Result<&'a str> {
    body(fields, field).ok_or(ContractError::Missing)?.text()
}

fn validate_ids(items: &[Part<'_>]) -> Result<()> {
    if items.len() > 128 {
        return Err(ContractError::Limit);
    }
    for (i, item) in items.iter().enumerate() {
        let value = item.text()?;
        id(value)?;
        if items.iter().take(i).any(|p| p.text() == Ok(value)) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn optional<'a>(v: &'a Value, field: &str) -> Result<Option<&'a Value>> {
    Ok(v.get(field)?.filter(|v| v.kind() != Json::Null))
}

fn same(v: Observed<'_>, expected: &str) -> Result<()> {
    v.inspect(|actual| actual == expected)?
        .then_some(())
        .ok_or(ContractError::Scope)
}

fn same_observed(a: Observed<'_>, b: Observed<'_>) -> Result<()> {
    a.inspect(|value| same(b, value))?
}

fn zonal(s: Subject<'_>, v: &Value, kind: &str) -> Result<()> {
    equal(v.required("zone")?, zone(s)?.as_str())?;
    let observed = v.required("id")?;
    observed.with_text(id)??;
    if let Some(srn) = v.get("srn")? {
        srn.with_text(|name| {
            let resource = Srn::parse(name).map_err(|_| ContractError::Value)?;
            resource
                .verify_scope(
                    s.destination.service(),
                    s.destination.locality(),
                    None,
                    kind,
                )
                .map_err(|_| ContractError::Scope)?;
            equal(observed, resource.resource_id())
        })??;
    }
    Ok(())
}

fn timestamp(v: &Value, field: &str) -> Result<Option<Timestamp>> {
    optional(v, field)?
        .map(|t| Ok(t.with_text(Timestamp::parse)??))
        .transpose()
}

fn chronology(v: &Value) -> Result<()> {
    if let (Some(a), Some(b)) = (timestamp(v, "created_at")?, timestamp(v, "updated_at")?)
        && a > b
    {
        return Err(ContractError::Combination);
    }
    Ok(())
}

fn unique(items: &[Value], field: Option<&str>, maximum: usize) -> Result<()> {
    if items.len() > maximum {
        return Err(ContractError::Limit);
    }
    fn value<'a>(item: &'a Value, field: Option<&str>) -> Result<&'a Value> {
        match field {
            Some(key) => Ok(item.required(key)?),
            None => Ok(item),
        }
    }
    for (n, item) in items.iter().enumerate() {
        value(item, field)?.with_text(|v| {
            for earlier in items.iter().take(n) {
                if value(earlier, field)?.with_text(|prev| v == prev)? {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        })??;
    }
    Ok(())
}
