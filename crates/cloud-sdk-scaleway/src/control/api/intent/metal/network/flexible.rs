use super::*;
use MetalChange::{Network, Observe};

pub(super) fn request(s: Subject<'_>, op: &str, change: MetalChange<'_>) -> Result<()> {
    match (op, change) {
        ("ListFlexibleIPs", Observe) => {
            super::super::request::inventory(s)?;
            description(s)?;
            strings(s, "server_ids", 100, uuid)?;
            strings(s, "status", 6, |v| match v {
                "attached" | "ready" | "detaching" | "updating" | "locked" | "error" => Ok(()),
                _ => Err(ContractError::Value),
            })?;
            Ok(())
        }
        ("GetFlexibleIP", Observe) => Ok(()),
        (
            "CreateFlexibleIP",
            Network(Change::Allocate {
                available,
                ipv6,
                target,
                reverse,
            }),
        ) => {
            scoped(s)?;
            if available == 0 {
                return Err(ContractError::Limit);
            }
            confirm(matches!(s.get("is_ipv6"), Some(Part::Bool(true))) == ipv6)?;
            match (s.get("server_id"), target) {
                (Some(Part::Text(server)), Some(selected)) => capacity(server, selected, 1)?,
                (None | Some(Part::Null), None) => {}
                _ => return Err(ContractError::Intent),
            }
            metadata(s, reverse, false)
        }
        ("UpdateFlexibleIP", Network(Change::Edit { reverse })) => metadata(s, reverse, true),
        ("DeleteFlexibleIP", Network(Change::Release(ip))) => {
            ip.check(s, required(s, "fip_id")?)?;
            confirm(ip.server.is_none() && ip.mac.is_none())
        }
        (
            "AttachFlexibleIP",
            Network(Change::Attach {
                group,
                from,
                target,
            }),
        ) => {
            transfer(s, group, from)?;
            confirm(from != Some(target.server))?;
            capacity(required(s, "server_id")?, target, group.len())
        }
        ("DetachFlexibleIP", Network(Change::Detach { group, from })) => {
            transfer(s, group, Some(from))
        }
        ("DetachFlexibleIP", Network(Change::Split { group, from, ip })) => {
            let first = lease::group(s, group)?;
            confirm(
                group.len() > 1
                    && first.server == Some(from)
                    && group.iter().any(|lease| lease.ip == ip),
            )?;
            selected(strings(s, "fips_ids", 1, uuid)?, &[ip])
        }
        ("GenerateMACAddr", Network(Change::Generate { ip, kind })) => {
            ip.check(s, required(s, "fip_id")?)?;
            if !lease::known_type(kind) {
                return Err(ContractError::Value);
            }
            confirm(ip.mac.is_none() && required(s, "mac_type")? == kind)
        }
        ("DeleteMACAddr", Network(Change::DeleteMac(group))) => {
            let first = lease::group(s, group)?;
            let id = required(s, "fip_id")?;
            confirm(first.mac.is_some() && group.iter().any(|lease| lease.ip == id))
        }
        ("DuplicateMACAddr", Network(Change::Duplicate { source, target })) => {
            source.check(s, required(s, "duplicate_from_fip_id")?)?;
            target.check(s, required(s, "fip_id")?)?;
            confirm(source.server.is_some() && source.server == target.server)?;
            virtual_mac(source, target)
        }
        ("MoveMACAddr", Network(Change::Move { source, target })) => {
            source.check(s, required(s, "fip_id")?)?;
            target.check(s, required(s, "dst_fip_id")?)?;
            virtual_mac(source, target)
        }
        _ => Err(ContractError::Intent),
    }
}

fn metadata(s: Subject<'_>, expected: Option<&str>, patch: bool) -> Result<()> {
    description(s)?;
    if patch {
        if s.fields.iter().any(|p| matches!(p.part, Part::Null)) {
            return Err(ContractError::Value);
        }
        if !["description", "tags", "reverse"]
            .iter()
            .any(|key| s.get(key).is_some())
        {
            return Err(ContractError::Missing);
        }
    }
    let actual = match s.get("reverse") {
        Some(Part::Text(name)) => {
            reverse(name)?;
            Some(*name)
        }
        _ => None,
    };
    confirm(expected == actual)
}

fn capacity(server: &str, target: MetalTarget<'_>, count: usize) -> Result<()> {
    confirm(server == target.server)?;
    let used = usize::try_from(target.used).map_err(|_| ContractError::Limit)?;
    if used.checked_add(count).is_none_or(|n| n > MAX_IPS) {
        return Err(ContractError::Limit);
    }
    Ok(())
}

fn transfer(s: Subject<'_>, group: &[MetalLease<'_>], from: Option<&str>) -> Result<()> {
    let first = lease::group(s, group)?;
    confirm(first.server == from)?;
    let ids = strings(s, "fips_ids", MAX_IPS, uuid)?;
    if ids.len() != group.len() {
        return Err(ContractError::Intent);
    }
    for (id, ip) in ids.iter().zip(group) {
        ip.check(s, id.text()?)?;
    }
    Ok(())
}

fn virtual_mac(source: &MetalLease<'_>, target: &MetalLease<'_>) -> Result<()> {
    confirm(source.ip != target.ip && source.mac.is_some() && target.mac.is_none())
}
