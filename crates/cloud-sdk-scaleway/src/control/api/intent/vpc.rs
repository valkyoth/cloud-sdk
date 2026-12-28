//! Regional VPC v2 and IPAM v1 contracts, after generated field validation.
use super::*;
use crate::control::{ipam::v1::api as ipam, vpc::v2::api as v2};
use crate::identity::{Region, ResourceId, Srn, Zone};
use crate::wire::json::Kind as Json;
use net::{Cidr, ip};

mod allocation;
mod approval;
mod changes;
mod inventory;
mod net;
mod observation;
mod reservation;
mod routing;
mod traffic;
mod written;

pub(super) use approval::Review;
pub use approval::VpcChange;

const HOPS: [&str; 3] = [
    "nexthop_resource_id",
    "nexthop_private_network_id",
    "nexthop_vpc_connector_id",
];

fn action(spec: &Spec) -> Option<&'static str> {
    match (spec.service.as_str(), spec.version) {
        ("vpc", ApiVersion::V2) | ("ipam", ApiVersion::V1) => spec.key.rsplit('/').next(),
        _ => None,
    }
}

fn region(s: Subject<'_>) -> Result<Region> {
    match s.destination.locality() {
        Locality::Regional(region) => Ok(region),
        _ => Err(ContractError::Route),
    }
}

fn zone(s: Subject<'_>, name: &str) -> Result<Zone> {
    let z = Zone::parse(name).map_err(|_| ContractError::Value)?;
    if z.region() != region(s)? {
        return Err(ContractError::Scope);
    }
    Ok(z)
}

fn uuid(text: &str) -> Result<()> {
    ResourceId::new(text)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn label(text: &str) -> Result<()> {
    if text.len() > 256 {
        return Err(ContractError::Limit);
    }
    if text.trim().is_empty() || text.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn bounded(n: usize, maximum: usize) -> Result<()> {
    if n > maximum {
        Err(ContractError::Limit)
    } else {
        Ok(())
    }
}

fn unique(items: &[Part<'_>], validate: fn(&str) -> Result<()>) -> Result<()> {
    bounded(items.len(), 256)?;
    for (i, item) in items.iter().enumerate() {
        let value = item.text()?;
        validate(value)?;
        if items.iter().take(i).any(|p| p.text() == Ok(value)) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn same(a: &Value, b: &Value) -> Result<bool> {
    Ok(a.with_text(|v| b.with_text(|w| v == w))??)
}

fn different(a: &Value, b: &Value) -> Result<()> {
    if same(a, b)? {
        return Err(ContractError::Duplicate);
    }
    Ok(())
}

fn present<'a>(item: &'a Value, key: &str) -> Result<Option<&'a Value>> {
    Ok(item.get(key)?.filter(|v| v.kind() != Json::Null))
}

fn flag(s: Subject<'_>, key: &str, actual: bool) -> Result<()> {
    if matches!(s.get(key), Some(Part::Bool(v)) if *v != actual) {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn member(filter: Option<&Part<'_>>, actual: &Value) -> Result<()> {
    if let Some(Part::Array(items)) = filter
        && !items.iter().any(|value| echo(actual, value).is_ok())
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn field(s: Subject<'_>, item: &Value, name: &str) -> Result<()> {
    if let Some(p) = s.get(name) {
        echo(item.required(name)?, p)?;
    }
    Ok(())
}

fn substring(s: Subject<'_>, key: &str, item: &Value) -> Result<()> {
    if let Some(Part::Text(expected)) = s.query(key)
        && !item.required("name")?.with_text(|v| v.contains(expected))?
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let op = action(spec).ok_or(ContractError::Route)?;
    region(s)?;
    for pair in s.fields {
        let name = pair.field.name;
        match &pair.part {
            Part::Text(v) if name.ends_with("_id") => uuid(v)?,
            Part::Array(ids) if name.ends_with("_ids") => unique(ids, uuid)?,
            Part::Array(tags) if name == "tags" => unique(tags, label)?,
            Part::Text(v) if matches!(name, "name" | "resource_name") => label(v)?,
            _ => {}
        }
    }
    if spec.method != Method::Get {
        let Approval::Vpc(review) = intent.approval else {
            return Err(ContractError::Intent);
        };
        review.check(s, spec)?;
        return changes::check(s, spec, op, review.change);
    }
    // Never broaden a project-bound list to all visible projects. The route
    // and overlap APIs have only a VPC or connector selector, not project_id.
    let organization_list = matches!(
        op,
        "ListVPCs" | "ListPrivateNetworks" | "ListIngressRules" | "ListVPCConnectors"
    );
    if s.account().project().is_none() {
        if !organization_list || s.query("organization_id").is_none() {
            return Err(ContractError::Scope);
        }
    } else if (organization_list || matches!(op, "ListIPs" | "ListSubnets"))
        && s.query("project_id").is_none()
    {
        return Err(ContractError::Scope);
    }
    match op {
        "ListIPs" => allocation::query(s)?,
        "ListVPCConnectors" => {
            if let Some(target) = s.query("target_vpc_id")
                && s.query("vpc_id")
                    .is_some_and(|id| id.text() == target.text())
            {
                return Err(ContractError::Combination);
            }
        }
        "ListRoutesWithNexthop" => {
            if s.query("vpc_id").is_none() {
                return Err(ContractError::Scope);
            }
            if HOPS.iter().filter(|k| s.query(k).is_some()).count() > 1 {
                return Err(ContractError::Combination);
            }
            if let Some(cidr) = s.query("contains") {
                family(s, Cidr::parse(cidr.text()?)?.ip.is_ipv6())?;
            }
        }
        "ListIngressRules" => {
            if let Some(hop) = s.query("nexthop_resource_ip") {
                family(s, ip(hop.text()?)?.is_ipv6())?;
            }
        }
        "ListVPCs"
        | "ListPrivateNetworks"
        | "ListSubnets"
        | "ListSubnetOverlaps"
        | "GetVPC"
        | "GetPrivateNetwork"
        | "GetRoute"
        | "GetAcl"
        | "GetVPCConnector"
        | "GetIngressRule"
        | "GetIP" => {}
        _ => return Err(ContractError::Route),
    }
    Ok(())
}

fn family(s: Subject<'_>, ipv6: bool) -> Result<()> {
    flag(s, "is_ipv6", ipv6).map_err(|_| ContractError::Combination)
}

fn resource<'a>(op: &str, row: &'a Value) -> Result<&'a Value> {
    if op == "ListRoutesWithNexthop" {
        Ok(row.required("route")?)
    } else {
        Ok(row)
    }
}

fn echoes(s: Subject<'_>, item: &Value) -> Result<()> {
    check_account(s.account(), item)?;
    if let Some(name) = item.get("region")? {
        equal(name, region(s)?.as_str())?;
    }
    for pair in s
        .fields
        .iter()
        .filter(|p| p.field.location == Location::Path)
    {
        if let Some(actual) = item.get(pair.field.name)? {
            echo(actual, &pair.part)?;
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let op = action(spec).ok_or(ContractError::Route)?;
    echoes(s, data)?;
    if matches!(op, "GetAcl" | "SetAcl") {
        routing::acl(s, data)?;
        return written::acl(s, data);
    }
    if matches!(
        op,
        "AddPrivateNetworkObjectStoragePrivateAccess"
            | "SetPrivateNetworksObjectStoragePrivateAccess"
    ) {
        return written::access(s, data);
    }
    let items = if let Some(pages) = spec.pages {
        let items = data.required(pages.name)?.array()?;
        bounded(items.len(), 100)?;
        items
    } else {
        core::slice::from_ref(data)
    };
    if op == "ListSubnetOverlaps" {
        return inventory::overlaps(s, items);
    }
    let (kind, path, filter) = match op {
        "ListIPs" | "GetIP" | "BookIP" | "UpdateIP" | "AttachIP" | "DetachIP" | "MoveIP" => {
            ("ips", "ip_id", "ip_ids")
        }
        "ListVPCs"
        | "GetVPC"
        | "CreateVPC"
        | "UpdateVPC"
        | "EnableRouting"
        | "EnableCustomRoutesPropagation"
        | "EnableObjectStoragePrivateAccess"
        | "DisableObjectStoragePrivateAccess" => ("vpcs", "vpc_id", ""),
        "ListVPCConnectors" | "GetVPCConnector" | "CreateVPCConnector" | "UpdateVPCConnector" => {
            ("vpc-connectors", "vpc_connector_id", "")
        }
        "ListPrivateNetworks"
        | "GetPrivateNetwork"
        | "CreatePrivateNetwork"
        | "UpdatePrivateNetwork"
        | "EnableDHCP" => (
            "private-networks",
            "private_network_id",
            "private_network_ids",
        ),
        "ListSubnets" => ("subnets", "", "subnet_ids"),
        "GetRoute" | "ListRoutesWithNexthop" | "CreateRoute" | "UpdateRoute" => {
            ("routes", "route_id", "")
        }
        "ListIngressRules" | "GetIngressRule" | "CreateIngressRule" | "UpdateIngressRule" => {
            ("ingress-rules", "rule_id", "")
        }
        _ => return Err(ContractError::Route),
    };
    for (index, row) in items.iter().enumerate() {
        let item = resource(op, row)?;
        let id = item.required("id")?;
        if let Some(target) = s.path(path) {
            echo(id, target)?;
        }
        member(s.query(filter), id)?;
        for prev in items.iter().take(index) {
            different(id, resource(op, prev)?.required("id")?)?;
        }
        inventory::identity(s, kind, item)?;
        match kind {
            "ips" => allocation::check(s, item)?,
            "routes" => routing::route(s, item, row, op == "ListRoutesWithNexthop")?,
            "ingress-rules" => routing::ingress(s, item)?,
            "private-networks" => inventory::private_network(s, item)?,
            "vpc-connectors" => inventory::connector(s, item)?,
            "vpcs" => inventory::vpc(s, item)?,
            "subnets" => inventory::subnet(s, item, None)?,
            _ => return Err(ContractError::Route),
        }
        if spec.method != Method::Get {
            written::check(s, op, item)?;
        }
    }
    Ok(())
}
