//! Regional InterLink v1beta1 and Site-to-Site VPN v1alpha1.

use super::*;
use crate::identity::{Region, ResourceId, Srn, Zone};
use crate::wire::json::Kind;

mod result;
mod review;
mod routing;
mod tunnel;
mod vpn;
pub use review::InterlinkReview;

fn action(spec: &Spec) -> Result<(bool, &'static str)> {
    if let Some(op) = spec.key.strip_prefix("interlink/v1beta1/Api/") {
        return Ok((false, op));
    }
    spec.key
        .strip_prefix("s2s_vpn/v1alpha1/Api/")
        .map(|op| (true, op))
        .ok_or(ContractError::Route)
}

fn region(s: Subject<'_>) -> Result<Region> {
    let Locality::Regional(region) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    Ok(region)
}

fn text<'a>(s: Subject<'a>, key: &str) -> Result<Option<&'a str>> {
    s.get(key).map(Part::text).transpose()
}

fn nested<'a>(obj: Option<&Part<'a>>, key: &str) -> Option<&'a Part<'a>> {
    let Part::Object(fields) = obj? else {
        return None;
    };
    input::find(fields, Location::Body, key)
}

fn nested_text<'a>(obj: Option<&Part<'a>>, key: &str) -> Result<Option<&'a str>> {
    nested(obj, key).map(Part::text).transpose()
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

fn id(value: &str) -> Result<()> {
    ResourceId::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn remote_asn(n: i128) -> Result<()> {
    if matches!(n, 0 | 12876 | 23456 | 65535 | 4294967295) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn fields(fields: &[Assigned<'_>]) -> Result<()> {
    for pair in fields {
        let key = pair.field.name;
        match &pair.part {
            Part::Null => return Err(ContractError::Value),
            Part::Object(children) => self::fields(children)?,
            Part::Text(value) if key.ends_with("_id") => id(value)?,
            Part::Text(value) => string(value)?,
            Part::Unsigned(0)
                if matches!(
                    key,
                    "bandwidth_mbps" | "link_bandwidth_mbps" | "secret_revision" | "revision"
                ) =>
            {
                return Err(ContractError::Value);
            }
            Part::Unsigned(n) if matches!(key, "peer_asn" | "asn") => remote_asn(i128::from(*n))?,
            Part::Array(items) if !key.ends_with("_ciphers") => {
                if items.len() > 256 {
                    return Err(ContractError::Limit);
                }
                if pair.field.location == Location::Query && items.is_empty() {
                    return Err(ContractError::Missing);
                }
                for (i, p) in items.iter().enumerate() {
                    let v = p.text()?;
                    string(v)?;
                    if key.ends_with("_ids") {
                        id(v)?;
                    }
                    if items.iter().take(i).any(|p| p.text() == Ok(v)) {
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
    let (vpn, op) = action(spec)?;
    region(s)?;
    fields(s.fields)?;
    if matches!(
        op,
        "ListPartners" | "ListPops" | "GetPartner" | "GetPop" | "ListVpnGatewayTypes"
    ) {
        return Ok(());
    }
    s.account().project().ok_or(ContractError::Scope)?;
    if spec.method == Method::Get {
        if !intent.sensitive {
            return Err(ContractError::Intent);
        }
        if spec.pages.is_some() && s.query("project_id").is_none() {
            return Err(ContractError::Scope);
        }
        if op == "ListLinks" {
            let kind = text(s, "kind")?;
            let dedicated = s.query("connection_id").is_some() || kind == Some("self_hosted");
            let hosted = s.query("partner_id").is_some()
                || s.query("pairing_key").is_some()
                || matches!(kind, Some("hosted" | "l2_hosted" | "l3_hosted"));
            if dedicated && hosted {
                return Err(ContractError::Combination);
            }
        }
        return Ok(());
    }
    if spec.method == Method::Patch && !s.fields.iter().any(|f| f.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    let Approval::Interlink(review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    review.check(s, spec, op, vpn)?;
    match op {
        "CreateRoutingPolicy" | "UpdateRoutingPolicy" => routing::request(s, review),
        "DeleteRoutingPolicy"
        | "EnableRoutePropagation"
        | "DisableRoutePropagation"
        | "DetachRoutingPolicy"
        | "SetRoutingPolicy" => Ok(()),
        _ if vpn => vpn::request(s, op, review),
        "CreateLink" => {
            if s.get("connection_id").is_some() == s.get("partner_id").is_some() {
                return Err(ContractError::Combination);
            }
            if let Some(vlan) = s.get("vlan")
                && !(1..=4094).contains(&vlan.integer()?)
            {
                return Err(ContractError::Value);
            }
            Ok(())
        }
        "UpdateLink" | "DeleteLink" | "AttachRoutingPolicy" | "AttachVpc" | "DetachVpc" => Ok(()),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let (vpn, op) = action(spec)?;
    result::check(s, vpn, op, data)
}

fn optional<'a>(item: &'a Value, key: &str) -> Result<Option<&'a Value>> {
    Ok(item.get(key)?.filter(|v| v.kind() != Kind::Null))
}

fn selected(s: Subject<'_>, query: &str, item: &Value, key: &str) -> Result<()> {
    let Some(part) = s.get(query) else {
        return Ok(());
    };
    let actual = item.required(key)?;
    match part {
        Part::Array(values) => {
            if !values.iter().any(|v| echo(actual, v).is_ok()) {
                return Err(ContractError::Scope);
            }
        }
        Part::Bool(expected) => {
            if actual.boolean()? != *expected {
                return Err(ContractError::Scope);
            }
        }
        _ => echo(actual, part)?,
    }
    Ok(())
}
