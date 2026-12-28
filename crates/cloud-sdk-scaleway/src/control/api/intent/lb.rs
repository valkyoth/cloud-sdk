//! Zonal Load Balancer contracts. The retired regional API is not an alias.
use super::*;
use crate::identity::{ResourceId, Srn, Zone};
use crate::wire::json::Kind as Json;
use core::net::IpAddr;

mod material;
mod policy;
mod pool;
mod resources;
mod results;
mod review;
mod syntax;
mod traffic;
mod writes;

pub use review::{LbChange, LbReview, LbRoutes};
use writes::Fields;

type Check = fn(Subject<'_>, &Value) -> Result<()>;

fn operation(spec: &Spec) -> Result<&str> {
    if spec.service.as_str() != "lb" || spec.version != ApiVersion::V1 {
        return Err(ContractError::Route);
    }
    spec.key
        .strip_prefix("lb/v1/ZonedApi/")
        .ok_or(ContractError::Route)
}

fn zone(s: Subject<'_>) -> Result<Zone> {
    match s.destination.locality() {
        Locality::Zonal(z) => Ok(z),
        _ => Err(ContractError::Route),
    }
}

fn read(name: &str, spec: &Spec) -> Result<(Option<&'static str>, Check)> {
    let sensitive = !matches!(name, "ListLbTypes" | "GetIp" | "ListIPs");
    if spec.owner != 35
        || spec.method != Method::Get
        || spec.risk != Risk::Read
        || spec.experimental
        || spec.precondition
        || spec.sensitive_read != sensitive
        || !matches!(spec.reply, schema::Reply::Json200)
    {
        return Err(ContractError::Route);
    }
    use resources::*;
    use traffic::*;
    Ok(match name {
        "GetAcl" => (None, acl),
        "GetBackend" => (None, backend),
        "GetCertificate" => (None, certificate),
        "GetFrontend" => (None, frontend),
        "GetIp" => (None, ip),
        "GetLb" => (None, balancer),
        "GetLbStats" | "ListBackendStats" => (Some("backend_servers_stats"), stats),
        "GetRoute" => (None, route),
        "GetSubscriber" => (None, subscriber),
        "ListAcls" => (Some("acls"), acl),
        "ListBackends" => (Some("backends"), backend),
        "ListCertificates" => (Some("certificates"), certificate),
        "ListFailoverGroups" => (Some("failover_groups"), failover),
        "ListFrontends" => (Some("frontends"), frontend),
        "ListIPs" => (Some("ips"), ip),
        "ListLbPrivateNetworks" => (Some("private_network"), network),
        "ListLbTypes" => (Some("lb_types"), offer),
        "ListLbs" => (Some("lbs"), balancer),
        "ListRoutes" => (Some("routes"), route),
        "ListSubscriber" => (Some("subscribers"), subscriber),
        _ => return Err(ContractError::Route),
    })
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let name = operation(spec)?;
    if s.destination.service() != spec.service || !spec.locations.admits(Locality::Zonal(zone(s)?))
    {
        return Err(ContractError::Route);
    }
    if name != "ListLbTypes" && s.account() == AccountScope::Unscoped {
        return Err(ContractError::Scope);
    }
    for field in s.fields {
        if field.field.location == Location::Path {
            uuid(field.part.text()?)?;
        }
    }
    if spec.owner == 36 {
        return writes::check(s, spec, intent, name);
    }
    read(name, spec)?;
    if matches!(name, "ListLbs" | "ListIPs" | "ListSubscriber") {
        let field = if s.account().project().is_some() {
            "project_id"
        } else {
            "organization_id"
        };
        if s.query(field).is_none() {
            return Err(ContractError::Scope);
        }
    }
    if name == "ListRoutes" && s.query("frontend_id").is_none() {
        return Err(ContractError::Scope);
    }
    for field in ["lb_id", "backend_id", "ipam_id", "frontend_id"] {
        if let Some(value) = s.query(field) {
            uuid(value.text()?)?;
        }
    }
    if let Some(value) = s.query("name") {
        syntax::label(value.text()?)?;
    }
    if let Some(part) = s.query("ip_address") {
        resources::ip_version(s, syntax::address(part.text()?)?)?;
    }
    for field in ["tags", "lb_ids"] {
        if let Some(Part::Array(items)) = s.query(field) {
            unique_inputs(items, if field == "tags" { syntax::label } else { uuid })?;
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let op = operation(spec)?;
    traffic::metadata(data)?;
    if spec.owner == 36 {
        return results::check(s, spec, op, data);
    }
    let (list, check) = read(op, spec)?;
    let Some(name) = list else {
        return check(s, data);
    };
    let items = data.required(name)?.array()?;
    // The full statistics call is unpaged. Never do a pairwise duplicate
    // search over that set: one backend has many instance/server observations.
    if let Some(page) = spec.pages {
        limit(
            items.len(),
            usize::try_from(page.maximum).map_err(|_| ContractError::Limit)?,
        )?;
    }
    let identity = match name {
        "lb_types" => "name",
        "private_network" => "private_network_id",
        "failover_groups" => "ipam_id",
        _ => "id",
    };
    for (i, item) in items.iter().enumerate() {
        check(s, item)?;
        if name != "backend_servers_stats" {
            unique_id(prior(items, i)?, item, identity)?;
        }
        if let Some(filter) = s.query("name") {
            let needle = filter.text()?;
            let matched = item.required("name")?.with_text(|actual| {
                if name == "certificates" {
                    actual == needle
                } else {
                    actual.contains(needle)
                }
            })?;
            if !matched {
                return Err(ContractError::Scope);
            }
        }
    }
    Ok(())
}

fn limit(len: usize, max: usize) -> Result<()> {
    if len > max {
        Err(ContractError::Limit)
    } else {
        Ok(())
    }
}

fn uuid(text: &str) -> Result<()> {
    ResourceId::new(text)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn prior<T>(items: &[T], index: usize) -> Result<&[T]> {
    items.get(..index).ok_or(ContractError::Limit)
}

fn unique_inputs(items: &[Part<'_>], check: fn(&str) -> Result<()>) -> Result<()> {
    limit(items.len(), 256)?;
    if items.is_empty() {
        return Err(ContractError::Missing);
    }
    for (i, item) in items.iter().enumerate() {
        let text = item.text()?;
        check(text)?;
        if prior(items, i)?.iter().any(|old| old.text() == Ok(text)) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn unique_id(prior: &[Value], value: &Value, key: &str) -> Result<()> {
    let id = value.required(key)?;
    for item in prior {
        let previous = item.required(key)?;
        if id.with_text(|v| previous.with_text(|p| p == v))?? {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn present<'a>(item: &'a Value, key: &str) -> Result<Option<&'a Value>> {
    Ok(item.get(key)?.filter(|v| v.kind() != Json::Null))
}

fn checked(value: &Value, check: fn(&str) -> Result<()>) -> Result<()> {
    value.with_text(check)?
}

fn same(a: &Value, b: &Value) -> Result<()> {
    a.with_text(|text| equal(b, text))?
}

fn optional_text(item: &Value, name: &str, check: fn(&str) -> Result<()>) -> Result<()> {
    if let Some(value) = present(item, name)? {
        checked(value, check)?;
    }
    Ok(())
}
