use super::*;
use net::{hostname, mac};

const POOLS: [&str; 5] = [
    "zonal",
    "regional",
    "private_network_id",
    "subnet_id",
    "vpc_id",
];

fn resource_filter(s: Subject<'_>) -> bool {
    s.fields.iter().any(|f| {
        f.field.name.starts_with("resource_") || matches!(f.field.name, "mac_address" | "vpc_id")
    })
}

pub(super) fn query(s: Subject<'_>) -> Result<()> {
    if let Some(value) = s.query("zonal") {
        zone(s, value.text()?)?;
    }
    if let Some(value) = s.query("mac_address") {
        mac(value.text()?)?;
    }
    if s.query("resource_id").is_some() && s.query("resource_ids").is_some()
        || s.query("resource_type").is_some() && s.query("resource_types").is_some()
        || matches!(s.query("attached"), Some(Part::Bool(false))) && resource_filter(s)
    {
        return Err(ContractError::Combination);
    }
    Ok(())
}

pub(super) fn check(s: Subject<'_>, item: &Value) -> Result<()> {
    let addr = item.required("address")?.with_text(Cidr::parse)??;
    if item.required("is_ipv6")?.boolean()? != addr.ip.is_ipv6() {
        return Err(ContractError::Combination);
    }
    flag(s, "is_ipv6", addr.ip.is_ipv6())?;
    source(s, item)?;
    let resource = item.get("resource")?;
    flag(s, "attached", resource.is_some())?;
    if let Some(resource) = resource {
        association(s, resource)?;
    } else if resource_filter(s) {
        return Err(ContractError::Scope);
    }
    if let Some(list) = item.get("reverses")? {
        let reverses = list.array()?;
        bounded(reverses.len(), 256)?;
        for reverse in reverses {
            reverse.required("hostname")?.with_text(hostname)??;
            if let Some(value) = present(reverse, "address")?
                && !addr.matches(value.with_text(ip)??)
            {
                return Err(ContractError::Scope);
            }
        }
    }
    Ok(())
}

fn source(s: Subject<'_>, item: &Value) -> Result<()> {
    let source = item.required("source")?;
    let mut selected = None;
    for key in POOLS {
        let value = present(source, key)?;
        let filter = if key == "vpc_id" {
            "source_vpc_id"
        } else {
            key
        };
        if key == "regional" {
            flag(s, key, value.is_some())?;
        } else if let Some(p) = s.query(filter) {
            echo(value.ok_or(ContractError::Scope)?, p)?;
        }
        if let Some(value) = value {
            if selected.replace(key).is_some() {
                return Err(ContractError::Combination);
            }
            if key.ends_with("_id") {
                value.with_text(uuid)??;
            }
        }
    }
    let locality = match selected.ok_or(ContractError::Missing)? {
        "zonal" => {
            let z = source.required("zonal")?.with_text(|v| zone(s, v))??;
            if let Some(declared) = item.get("zone")? {
                equal(declared, z.as_str())?;
            }
            Locality::Zonal(z)
        }
        pool => {
            if pool == "regional" && !source.required("regional")?.boolean()? {
                return Err(ContractError::Value);
            }
            if item.get("zone")?.is_some() {
                return Err(ContractError::Scope);
            }
            s.destination.locality()
        }
    };
    inventory::srn(item, "ips", locality)
}

fn association(s: Subject<'_>, resource: &Value) -> Result<()> {
    if resource.get("vpc_id")?.is_some() {
        field(s, resource, "vpc_id")?;
    }
    let id = resource.required("id")?;
    let kind = resource.required("type")?;
    id.with_text(uuid)??;
    kind.with_text(label)??;
    for (name, value) in [("resource_id", id), ("resource_type", kind)] {
        if let Some(input) = s.query(name) {
            echo(value, input)?;
        }
    }
    member(s.query("resource_ids"), id)?;
    member(s.query("resource_types"), kind)?;
    substring(s, "resource_name", resource)?;
    let address = present(resource, "mac_address")?
        .map(|v| v.with_text(mac)?)
        .transpose()?;
    if let Some(expected) = s.query("mac_address")
        && address != Some(mac(expected.text()?)?)
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}
