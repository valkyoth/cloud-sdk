use super::*;

pub(super) fn check(
    s: Subject<'_>,
    b: BodyFields<'_>,
    action: &str,
    review: &ComputeIntent<'_>,
) -> Result<()> {
    if matches!(action, "CreateTemplate" | "UpdateTemplate") {
        return template(b, action, review);
    }
    if let Some(value) = b.text("name")?
        && !value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b' '))
    {
        return Err(ContractError::Value);
    }
    if action == "UpdateServer" {
        if b.has("server_type") || b.has("dedicated_pool_id") {
            review.require(Effect::Resize)?;
            if review.power()? != Stopped {
                return Err(ContractError::Combination);
            }
        }
        if b.has("boot_volume_id") {
            review.require(Effect::Replace)?;
            if review.power()? != Stopped {
                return Err(ContractError::Combination);
            }
            if let Some(disk) = b.text("boot_volume_id")? {
                review.relationship(disk, Some(path(s, "server_id")?))?;
            }
        }
        if b.has("windows_rdp_ssh_key_id") {
            review.require(Effect::RemoveProtection)?;
        }
    }
    if let Some(public) = b.nested("public_network_interface")? {
        review.require(Effect::NetworkPolicy)?;
        if public.has("ips") {
            unique(public.array("ips")?, "ipam_ip_id", |entry| {
                let allocation = choice(entry, "ipam_ip_id", "new_ip")?;
                if let Some(ip) = allocation {
                    ip.require("type")?;
                }
                Ok(())
            })?;
        } else if !public.has("security_group_id") {
            return Err(ContractError::Missing);
        }
    }
    if b.has("volumes") {
        unique(b.array("volumes")?, "volume_id", |entry| {
            let kind = entry.require("volume_type")?;
            if let Some(spec) = choice(entry, "volume_id", "new_volume")? {
                spec.require("name")?;
                volume(spec, kind)?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn choice<'a>(b: BodyFields<'a>, existing: &str, create: &str) -> Result<Option<BodyFields<'a>>> {
    match (b.text(existing)?, b.nested(create)?) {
        (Some(_), None) => Ok(None),
        (None, Some(new)) => Ok(Some(new)),
        (None, None) => Err(ContractError::Missing),
        _ => Err(ContractError::Combination),
    }
}

fn template(b: BodyFields<'_>, action: &str, review: &ComputeIntent<'_>) -> Result<()> {
    if action == "UpdateTemplate" {
        if b.has("server_type") || b.has("public_ip_v4_count") || b.has("public_ip_v6_count") {
            review.require(Effect::Resize)?;
        }
        if b.has("windows_rdp_ssh_key_id") {
            review.require(Effect::RemoveProtection)?;
        }
        if b.has("update_private_networks") || b.has("update_volumes") || b.has("filesystem_ids") {
            review.require(Effect::Replace)?;
        }
    }
    for count in ["public_ip_v4_count", "public_ip_v6_count"] {
        if b.has(count) && b.number(count)?.is_none() {
            return Err(ContractError::Value);
        }
    }
    let ips = b
        .number("public_ip_v4_count")?
        .unwrap_or_default()
        .checked_add(b.number("public_ip_v6_count")?.unwrap_or_default())
        .ok_or(ContractError::Limit)?;
    if ips > 512 {
        return Err(ContractError::Limit);
    }
    let networks = b.nested("update_private_networks")?;
    if b.has("security_group_id") || ips > 0 || networks.is_some() || b.has("private_networks") {
        review.require(Effect::NetworkPolicy)?;
    }
    if networks.is_some() || b.has("private_networks") {
        let entries = networks.unwrap_or(b).array("private_networks")?;
        unique(entries, "private_network_id", |entry| {
            entry.require("private_network_id").map(|_| ())
        })?;
    }
    let disks = b.nested("update_volumes")?;
    if disks.is_some() || b.has("volumes") {
        let entries = disks.unwrap_or(b).array("volumes")?;
        for entry in entries {
            let disk = BodyFields::object(entry)?;
            disk.require("name")?;
            volume(disk, disk.require("volume_type")?)?;
        }
    }
    Ok(())
}

pub(super) fn volume(b: BodyFields<'_>, kind: &str) -> Result<()> {
    let source = b.value("base_snapshot_id").is_some() || b.value("image_label").is_some();
    if !source && b.number("size")?.is_none() {
        return Err(ContractError::Missing);
    }
    if kind == "scratch" && source
        || b.has("perf_iops") && (kind != "sbs" || !matches!(b.number("perf_iops")?, Some(1..)))
    {
        return Err(ContractError::Combination);
    }
    Ok(())
}

fn unique(
    entries: &[Part<'_>],
    field: &str,
    check: impl Fn(BodyFields<'_>) -> Result<()>,
) -> Result<()> {
    for (i, item) in entries.iter().enumerate() {
        let entry = BodyFields::object(item)?;
        check(entry)?;
        if let Some(value) = entry.text(field)? {
            for earlier in entries.iter().take(i) {
                if BodyFields::object(earlier)?.text(field)? == Some(value) {
                    return Err(ContractError::Duplicate);
                }
            }
        }
    }
    Ok(())
}
