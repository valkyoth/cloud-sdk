use super::*;
use MetalNetwork as Change;
use flexible_ip::v1alpha1::api as fip;

mod flexible;
mod lease;
mod private;
mod reply;
mod review;

pub use lease::MetalLease;
pub use review::*;

const MAX_NETWORKS: usize = 8;
const MAX_IPS: usize = 64;

pub(super) fn action(spec: &Spec) -> Result<&str> {
    use ApiVersion::{V1, V1Alpha1, V3};
    let (api, op) = spec.key.rsplit_once('/').ok_or(ContractError::Route)?;
    match ((spec.service.as_str(), spec.version, api), op) {
        (("baremetal", V1, "baremetal/v1/Api"), "UpdateIP")
        | (
            ("baremetal", V1, "baremetal/v1/PrivateNetworkApi")
            | ("baremetal", V3, "baremetal/v3/PrivateNetworkApi"),
            "ListServerPrivateNetworks"
            | "AddServerPrivateNetwork"
            | "SetServerPrivateNetworks"
            | "DeleteServerPrivateNetwork",
        )
        | (
            ("flexible-ip", V1Alpha1, "flexible_ip/v1alpha1/Api"),
            "ListFlexibleIPs" | "GetFlexibleIP" | "CreateFlexibleIP" | "UpdateFlexibleIP"
            | "AttachFlexibleIP" | "DetachFlexibleIP" | "DeleteFlexibleIP" | "GenerateMACAddr"
            | "DeleteMACAddr" | "DuplicateMACAddr" | "MoveMACAddr",
        ) => Ok(op),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn request(
    s: Subject<'_>,
    spec: &Spec,
    op: &str,
    review: &MetalReview<'_>,
) -> Result<()> {
    if op != "ListFlexibleIPs" {
        project(s)?;
    }
    if spec.service.as_str() == "flexible-ip" {
        return flexible::request(s, op, review.change);
    }
    if op == "UpdateIP" {
        let MetalChange::Network(Change::Reverse(name)) = review.change else {
            return Err(ContractError::Intent);
        };
        let actual = required(s, "reverse")?;
        reverse(actual)?;
        return confirm(actual == name);
    }
    let v3 = spec.version == ApiVersion::V3;
    if !v3 && zone(s)? != Zone::FrPar2 {
        return Err(ContractError::Scope);
    }
    private::request(s, op, v3, review.change)
}

pub(super) fn result(s: Subject<'_>, spec: &Spec, op: &str, data: &Value) -> Result<()> {
    if spec.service.as_str() == "flexible-ip" {
        return reply::check(s, spec, op, data);
    }
    if op == "UpdateIP" {
        parent(s, data)?;
        echo(
            data.required("id")?,
            s.path("ip_id").ok_or(ContractError::Missing)?,
        )?;
        response::address(data)?;
        return equal(data.required("reverse")?, required(s, "reverse")?);
    }
    private::result(s, op, spec.version == ApiVersion::V3, data)
}

fn parent(s: Subject<'_>, item: &Value) -> Result<()> {
    check_account(s.account(), item)?;
    if let Some(actual) = item.get("zone")? {
        equal(actual, zone(s)?.as_str())?;
    }
    if let (Some(expected), Some(server)) = (s.get("server_id"), item.get("server_id")?) {
        echo(server, expected)?;
    }
    Ok(())
}

fn reverse(value: &str) -> Result<()> {
    let name = value.strip_suffix('.').unwrap_or(value);
    hostname(name)?;
    if !name.contains('.') || !name.bytes().any(|b| b.is_ascii_alphabetic()) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn same(a: &Value, b: &Value) -> Result<bool> {
    Ok(a.with_text(|s| b.with_text(|other| s == other))??)
}

fn unique_strings(items: &[Value], max: usize, validate: fn(&str) -> Result<()>) -> Result<()> {
    if items.len() > max {
        return Err(ContractError::Limit);
    }
    for (index, item) in items.iter().enumerate() {
        item.with_text(validate)??;
        for previous in items.iter().take(index) {
            if same(previous, item)? {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

fn matches_any(values: &[Value], parts: &[Part<'_>]) -> bool {
    values
        .iter()
        .any(|item| parts.iter().any(|part| echo(item, part).is_ok()))
}
