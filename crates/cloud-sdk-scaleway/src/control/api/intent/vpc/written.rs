//! Check effects exposed by a successful response. A missing echo of an
//! unobservable side effect still needs an independent follow-up read.
use super::*;
use changes::{get, object, required};
use net::mac;

fn selection(s: Subject<'_>, key: &str, data: &Value) -> Result<()> {
    let desired = match s.get(key) {
        Some(Part::Array(items)) => items.as_slice(),
        Some(Part::Null) => &[],
        None => return Ok(()),
        _ => return Err(ContractError::Value),
    };
    let actual = data.required(key)?.array()?;
    // Submitted values have already been checked for duplicates.
    if actual.len() != desired.len()
        || !desired
            .iter()
            .all(|p| actual.iter().any(|v| echo(v, p).is_ok()))
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn access(s: Subject<'_>, data: &Value) -> Result<()> {
    field(s, data, "vpc_id")?;
    let ids = data.required("private_network_ids")?.array()?;
    bounded(ids.len(), 256)?;
    for (i, id) in ids.iter().enumerate() {
        id.with_text(uuid)??;
        for previous in ids.iter().take(i) {
            different(id, previous)?;
        }
    }
    if let Some(selected) = s.get("private_network_id")
        && !ids.iter().any(|id| echo(id, selected).is_ok())
    {
        return Err(ContractError::Scope);
    }
    selection(s, "private_network_ids", data)
}

fn cleared(value: &Value) -> Result<()> {
    if value.kind() != Json::Null {
        equal(value, "")?;
    }
    Ok(())
}

pub(super) fn acl(s: Subject<'_>, data: &Value) -> Result<()> {
    let Some(Part::Array(expected)) = s.get("rules") else {
        return Ok(());
    };
    field(s, data, "default_policy")?;
    let actual = data.required("rules")?.array()?;
    if actual.len() != expected.len() {
        return Err(ContractError::Scope);
    }
    for (rule, submitted) in actual.iter().zip(expected) {
        for f in object(submitted)? {
            let item = rule.required(f.field.name)?;
            match f.field.name {
                "source" | "destination" => match_range(item, &f.part)?,
                "description" if matches!(f.part, Part::Null) => cleared(item)?,
                _ => echo(item, &f.part)?,
            }
        }
    }
    Ok(())
}

fn match_range(value: &Value, part: &Part<'_>) -> Result<()> {
    let observed = value.with_text(Cidr::parse)??;
    let intended = Cidr::parse(part.text()?)?;
    if !(observed.contains(intended) && intended.contains(observed)) {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn state(data: &Value, key: &str, expected: bool) -> Result<()> {
    if data.required(key)?.boolean()? != expected {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn check(s: Subject<'_>, op: &str, item: &Value) -> Result<()> {
    observation::check(s, op, item)?;
    field(s, item, "name")?;
    selection(s, "tags", item)?;
    match s.get("description") {
        Some(Part::Null) => cleared(item.required("description")?)?,
        Some(value) => echo(item.required("description")?, value)?,
        None => {}
    }
    for (setting, result) in [
        ("enable_routing", "routing_enabled"),
        ("enable_transitivity", "transitivity_enabled"),
        (
            "default_route_propagation_enabled",
            "default_route_propagation_enabled",
        ),
    ] {
        if let Some(Part::Bool(requested)) = s.get(setting) {
            state(item, result, *requested)?;
        }
    }
    match op {
        "EnableDHCP" => state(item, "dhcp_enabled", true)?,
        "EnableRouting" => state(item, "routing_enabled", true)?,
        "EnableCustomRoutesPropagation" => state(item, "custom_routes_propagation_enabled", true)?,
        "EnableObjectStoragePrivateAccess" => {
            state(item, "object_storage_private_access_enabled", true)?
        }
        "DisableObjectStoragePrivateAccess" => {
            state(item, "object_storage_private_access_enabled", false)?
        }
        "CreatePrivateNetwork" => subnets(s, item)?,
        "CreateRoute" | "UpdateRoute" => {
            equal(item.required("type")?, "custom")?;
            state(item, "is_read_only", false)?;
            if let Some(dest) = s.get("destination") {
                match_range(item.required("destination")?, dest)?;
            }
        }
        "CreateIngressRule" | "UpdateIngressRule" => {
            if let Some(source) = s.get("source") {
                match_range(item.required("source")?, source)?;
            }
        }
        "BookIP" | "AttachIP" | "MoveIP" | "DetachIP" | "UpdateIP" => allocation(s, op, item)?,
        _ => {}
    }
    Ok(())
}

fn subnets(s: Subject<'_>, item: &Value) -> Result<()> {
    if let Some(Part::Array(expected)) = s.get("subnets") {
        // The provider may also allocate the other address family.
        let actual = item.required("subnets")?.array()?;
        for entry in expected {
            let wanted = Cidr::network(entry.text()?)?;
            let mut found = false;
            for subnet in actual {
                found |= subnet.required("subnet")?.with_text(Cidr::network)?? == wanted;
            }
            if !found {
                return Err(ContractError::Scope);
            }
        }
    }
    Ok(())
}

fn allocation(s: Subject<'_>, op: &str, item: &Value) -> Result<()> {
    let allocated = item.required("address")?.with_text(Cidr::parse)??;
    if op == "BookIP" {
        let source = object(s.get("source").ok_or(ContractError::Missing)?)?;
        echo(
            item.required("source")?.required("private_network_id")?,
            get(source, "private_network_id")?,
        )?;
        if allocated.ip.is_ipv6() != matches!(s.get("is_ipv6"), Some(Part::Bool(true)))
            || s.get("address").is_some() && allocated.ip != ip(required(s, "address")?)?
        {
            return Err(ContractError::Scope);
        }
    }
    if let Some(Part::Array(entries)) = s.get("reverses") {
        let actual = item.required("reverses")?.array()?;
        if entries.len() != actual.len() {
            return Err(ContractError::Scope);
        }
        for entry in entries {
            let fields = object(entry)?;
            let target = match input::find(fields, Location::Body, "address") {
                Some(Part::Text(v)) => ip(v)?,
                _ => allocated.ip,
            };
            let mut found = false;
            for value in actual {
                let address = present(value, "address")?
                    .map(|v| v.with_text(ip)?)
                    .transpose()?
                    .unwrap_or(allocated.ip);
                if address == target {
                    echo(value.required("hostname")?, get(fields, "hostname")?)?;
                    found = true;
                    break;
                }
            }
            if !found {
                return Err(ContractError::Scope);
            }
        }
    }
    if op == "UpdateIP" {
        return Ok(());
    }
    let desired = match op {
        "DetachIP" => None,
        "MoveIP" => s.get("to_resource"),
        _ => s.get("resource"),
    };
    match (desired, item.get("resource")?) {
        (None, None) => {}
        (Some(input), Some(device)) => {
            let (expected, name) = reservation::device(input)?;
            equal(device.required("type")?, "custom")?;
            if device.required("mac_address")?.with_text(mac)?? != expected {
                return Err(ContractError::Scope);
            }
            if let Some(name) = name {
                equal(device.required("name")?, name)?;
            }
        }
        _ => return Err(ContractError::Scope),
    }
    Ok(())
}
