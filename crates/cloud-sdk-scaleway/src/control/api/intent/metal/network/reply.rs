use super::*;
use core::net::IpAddr;

pub(super) fn check(s: Subject<'_>, spec: &Spec, op: &str, data: &Value) -> Result<()> {
    let rows = match op {
        "ListFlexibleIPs" => data.required("flexible_ips")?.array()?,
        "AttachFlexibleIP" | "DetachFlexibleIP" => {
            let ids = array(s, "fips_ids", MAX_IPS)?;
            let rows = data.required("flexible_ips")?.array()?;
            if rows.len() != ids.len()
                || data.required("total_count")?.unsigned()?
                    != u64::try_from(ids.len()).map_err(|_| ContractError::Limit)?
            {
                return Err(ContractError::Scope);
            }
            rows
        }
        "GetFlexibleIP" | "CreateFlexibleIP" | "UpdateFlexibleIP" | "GenerateMACAddr"
        | "DuplicateMACAddr" | "MoveMACAddr" => core::slice::from_ref(data),
        _ => return Err(ContractError::Route),
    };
    response::unique(rows, 100)?;
    let mut group_mac = None;
    for item in rows {
        identity(s, item)?;
        item.required("project_id")?.with_text(uuid)??;
        item.required("organization_id")?.with_text(uuid)??;
        response::times(item)?;
        let id = item.required("id")?;
        // Move returns one FlexibleIP without specifying which endpoint.
        // Never accept a third identity or follow a returned resource name.
        let destination = op == "MoveMACAddr" && equal(id, required(s, "dst_fip_id")?).is_ok();
        let key = if destination { "dst_fip_id" } else { "fip_id" };
        response::resource(s, spec, item, "flexible-ips", key)?;
        if let Some(Part::Array(ids)) = s.get("fips_ids")
            && !ids.iter().any(|v| echo(id, v).is_ok())
        {
            return Err(ContractError::Scope);
        }
        let ipv6 = item.required("ip_address")?.with_text(block)??;
        if op == "CreateFlexibleIP" && ipv6 != matches!(s.get("is_ipv6"), Some(Part::Bool(true))) {
            return Err(ContractError::Scope);
        }
        attachment(s, op, item)?;
        let mac = item.get("mac_address")?.filter(|v| v.kind() != Json::Null);
        if op == "MoveMACAddr"
            && mac.is_some() != destination
            && item
                .required("status")?
                .with_text(|v| matches!(v, "ready" | "attached"))?
        {
            return Err(ContractError::Scope);
        }
        if rows.len() > 1
            && s.get("fips_ids").is_some()
            && let Some(mac) = mac
        {
            let value = mac.required("mac_address")?;
            if let Some(first) = group_mac
                && !same(first, value)?
            {
                return Err(ContractError::Scope);
            }
            group_mac = Some(value);
        }
        metadata(s, item)?;
    }
    if op == "DetachFlexibleIP" {
        let Approval::Metal(review) = s.intent.approval else {
            return Err(ContractError::Intent);
        };
        let selected = match review.change {
            MetalChange::Network(Change::Detach { group, .. }) => group,
            MetalChange::Network(Change::Split { group, ip, .. }) => core::slice::from_ref(
                group
                    .iter()
                    .find(|lease| lease.ip == ip)
                    .ok_or(ContractError::Scope)?,
            ),
            _ => return Err(ContractError::Intent),
        };
        View::<fip::DetachFlexibleIPsResponse>::new(data)?.check_metal_detach(selected)?;
    }
    Ok(())
}

fn block(address: &str) -> Result<bool> {
    let (text, prefix) = address.split_once('/').unwrap_or((address, "32"));
    let ip = text.parse::<IpAddr>().map_err(|_| ContractError::Value)?;
    if ip.is_multicast() || ip.is_unspecified() || ip.is_loopback() {
        return Err(ContractError::Value);
    }
    match ip {
        IpAddr::V4(v) if prefix == "32" && !v.is_broadcast() => Ok(false),
        IpAddr::V6(v) if prefix == "64" && (u128::from(v) & u128::from(u64::MAX)) == 0 => Ok(true),
        _ => Err(ContractError::Value),
    }
}

fn attachment(s: Subject<'_>, op: &str, item: &Value) -> Result<()> {
    let server = item.get("server_id")?.filter(|v| v.kind() != Json::Null);
    let status = item.required("status")?;
    status.with_text(|v| label(v, 64))??;
    if status.with_text(|v| match v {
        "attached" => server.is_none() || op == "DetachFlexibleIP",
        "ready" => {
            server.is_some()
                || matches!(op, "AttachFlexibleIP" | "DuplicateMACAddr")
                || op == "CreateFlexibleIP" && matches!(s.get("server_id"), Some(Part::Text(_)))
        }
        _ => false,
    })? {
        return Err(ContractError::Scope);
    }
    if let Some(server) = server {
        server.with_text(uuid)??;
        if op == "AttachFlexibleIP" || op == "CreateFlexibleIP" {
            let Some(Part::Text(target)) = s.get("server_id") else {
                return Err(ContractError::Scope);
            };
            equal(server, target)?;
        }
    }
    if let Some(Part::Array(ids)) = s.query("server_ids")
        && !ids
            .iter()
            .any(|id| server.is_some_and(|v| echo(v, id).is_ok()))
    {
        return Err(ContractError::Scope);
    }
    if let Some(Part::Array(values)) = s.query("status")
        && !values.iter().any(|v| echo(status, v).is_ok())
    {
        return Err(ContractError::Scope);
    }
    if let Some(mac) = item.get("mac_address")?.filter(|v| v.kind() != Json::Null) {
        if !same(mac.required("id")?, item.required("id")?)? {
            return Err(ContractError::Scope);
        }
        equal(mac.required("zone")?, zone(s)?.as_str())?;
        check_account(s.account(), mac)?;
        response::times(mac)?;
        mac.required("mac_address")?.with_text(unicast)??;
        mac.required("status")?.with_text(|v| label(v, 64))??;
        let kind = mac.required("mac_type")?;
        kind.with_text(|v| label(v, 64))??;
        if let Some(expected) = s.get("mac_type") {
            echo(kind, expected)?;
        }
    } else if matches!(op, "GenerateMACAddr" | "DuplicateMACAddr")
        && status.with_text(|v| matches!(v, "ready" | "attached"))?
    {
        return Err(ContractError::Missing);
    }
    Ok(())
}

fn unicast(address: &str) -> Result<()> {
    if address.len() != 17 {
        return Err(ContractError::Value);
    }
    let mut nonzero = false;
    for (index, part) in address.split(':').enumerate() {
        if part.len() != 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(ContractError::Value);
        }
        let byte = u8::from_str_radix(part, 16).map_err(|_| ContractError::Value)?;
        if index == 0 && byte & 1 != 0 {
            return Err(ContractError::Value);
        }
        nonzero |= byte != 0;
    }
    if !nonzero {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn metadata(s: Subject<'_>, item: &Value) -> Result<()> {
    if let Some(value) = item.get("description")? {
        value.with_text(|v| {
            if v.len() > 1020 || v.chars().count() > 255 {
                Err(ContractError::Limit)
            } else if v.contains('\0') {
                Err(ContractError::Value)
            } else {
                Ok(())
            }
        })??;
    }
    if let Some(value) = item.get("reverse")? {
        value.with_text(|v| if v.is_empty() { Ok(()) } else { reverse(v) })??;
    }
    for key in ["reverse", "description"] {
        if let Some(Part::Text(expected)) = s.get(key) {
            equal(item.required(key)?, expected)?;
        }
    }
    let tags = match item.get("tags")? {
        Some(values) => values.array()?,
        None => &[],
    };
    unique_strings(tags, 50, |v| label(v, 128))?;
    if let Some(Part::Array(filter)) = s.query("tags") {
        if !matches_any(tags, filter) {
            return Err(ContractError::Scope);
        }
    } else if let Some(Part::Array(values)) = s.get("tags")
        && (tags.len() != values.len()
            || !values
                .iter()
                .all(|v| tags.iter().any(|tag| echo(tag, v).is_ok())))
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}
