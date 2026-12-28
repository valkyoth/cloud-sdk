//! Public Gateway v2 only. No fallback to legacy DHCP or v1 operations.

use super::*;
use crate::identity::{ResourceId, Srn};
use crate::wire::json::Kind;
use core::net::Ipv4Addr;

mod bastion;
mod pat;
mod result;
mod review;
pub use review::GatewayReview;

fn action(spec: &Spec) -> Result<&'static str> {
    spec.key
        .strip_prefix("vpc_gw/v2/Api/")
        .ok_or(ContractError::Route)
}

fn text<'a>(s: Subject<'a>, key: &str) -> Result<&'a str> {
    s.get(key).ok_or(ContractError::Missing)?.text()
}

fn id(value: &str) -> Result<()> {
    ResourceId::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn string(value: &str) -> Result<()> {
    if value.len() > 1024 {
        return Err(ContractError::Limit);
    }
    if value.trim().is_empty() || value.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn ipv4(value: &str) -> Result<Ipv4Addr> {
    let addr = value
        .parse::<Ipv4Addr>()
        .map_err(|_| ContractError::Value)?;
    if addr.is_unspecified()
        || addr.is_broadcast()
        || addr.is_loopback()
        || addr.is_multicast()
        || addr.is_link_local()
    {
        return Err(ContractError::Value);
    }
    Ok(addr)
}

fn reverse(value: &str) -> Result<()> {
    if value.is_empty() {
        return Ok(());
    }
    let name = value.strip_suffix('.').unwrap_or(value);
    if name.len() > 253
        || name.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn fields(s: Subject<'_>, spec: &Spec, action: &str) -> Result<()> {
    if spec.method == Method::Patch && !s.fields.iter().any(|f| f.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    for field in s.fields {
        let key = field.field.name;
        match &field.part {
            // Detachment uses an empty string, not null. The same applies to reverse DNS.
            Part::Text(value) if action == "UpdateIP" && key == "reverse" => reverse(value)?,
            Part::Text("") if action == "UpdateIP" && key == "gateway_id" => {}
            Part::Text(value) if key.ends_with("_id") => id(value)?,
            Part::Text(value) => string(value)?,
            Part::Null => return Err(ContractError::Value),
            Part::Array(values) if key != "pat_rules" => {
                if values.len() > 256 {
                    return Err(ContractError::Limit);
                }
                for (i, p) in values.iter().enumerate() {
                    let value = p.text()?;
                    string(value)?;
                    if key.ends_with("_ids") {
                        id(value)?;
                    }
                    if key == "private_ips" {
                        pat::private(value)?;
                    }
                    if values.iter().take(i).any(|p| p.text() == Ok(value)) {
                        return Err(ContractError::Duplicate);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let op = action(spec)?;
    if op == "ListGatewayTypes" {
        return Ok(());
    }
    s.account().project().ok_or(ContractError::Scope)?;
    fields(s, spec, op)?;
    if matches!(op, "ListGateways" | "ListIPs") {
        return s
            .query("project_id")
            .map(|_| ())
            .ok_or(ContractError::Scope);
    }
    if matches!(op, "GetGateway" | "GetIP") {
        return Ok(());
    }
    let Approval::Gateways(review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    review.check(s, spec, op)?;
    match op {
        "CreateGateway" | "UpdateGateway" => {
            if let Some(port) = s.get("bastion_port")
                && !(1024..=59999).contains(&port.integer()?)
            {
                return Err(ContractError::Value);
            }
            if matches!(
                s.get("routing_type"),
                Some(Part::Text("unknown_routing_type"))
            ) {
                return Err(ContractError::Value);
            }
        }
        "CreateGatewayNetwork" | "UpdateGatewayNetwork" => {
            if matches!(s.get("push_default_route"), Some(Part::Bool(true)))
                && matches!(s.get("enable_masquerade"), Some(Part::Bool(false)))
            {
                return Err(ContractError::Combination);
            }
        }
        "CreatePatRule" | "SetPatRules" | "UpdatePatRule" => pat::request(s, op, review)?,
        "AddBastionAllowedIPs" | "SetBastionAllowedIPs" | "DeleteBastionAllowedIPs" => {
            bastion::request(s, op, review)?;
        }
        "ListGatewayNetworks"
        | "GetGatewayNetwork"
        | "DeleteGatewayNetwork"
        | "ListPatRules"
        | "GetPatRule"
        | "DeletePatRule"
        | "UpgradeGateway"
        | "RefreshSSHKeys"
        | "DeleteGateway"
        | "CreateIP"
        | "UpdateIP"
        | "DeleteIP" => {}
        _ => return Err(ContractError::Route),
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    result::check(s, action(spec)?, data)
}

fn selected(s: Subject<'_>, query: &str, item: &Value, key: &str) -> Result<()> {
    match s.get(query) {
        None => Ok(()),
        Some(Part::Array(values)) => {
            let actual = item.required(key)?;
            if values.iter().any(|value| {
                echo(actual, value).is_ok()
                    || query == "status" && matches!(value, Part::Text("unknown_status"))
            }) {
                return Ok(());
            }
            Err(ContractError::Scope)
        }
        Some(Part::Bool(expected)) => {
            if item.required(key)?.boolean()? != *expected {
                return Err(ContractError::Scope);
            }
            Ok(())
        }
        Some(p) => echo(item.required(key)?, p),
    }
}
