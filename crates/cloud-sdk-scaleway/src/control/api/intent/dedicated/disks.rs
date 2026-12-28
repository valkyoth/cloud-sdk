use super::api::{GetOS, OS, Offer, OfferLicenseInfo};
use super::change::{nonempty, number, text};
use super::*;

fn inventory(s: Subject<'_>, disks: &[DedicatedDisk<'_>]) -> Result<()> {
    limit(disks, 128)?;
    if disks.is_empty() {
        return Err(ContractError::Missing);
    }
    for (i, disk) in disks.iter().enumerate() {
        if disk.server_id != number(s, "server_id")? {
            return Err(ContractError::Scope);
        }
        label(disk.connector)?;
        if disk.id == 0 || disk.capacity == 0 {
            return Err(ContractError::Value);
        }
        if disks
            .iter()
            .take(i)
            .any(|prior| prior.id == disk.id || prior.connector == disk.connector)
        {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn field<'a>(item: &'a Part<'a>, name: &str) -> Result<&'a Part<'a>> {
    let Part::Object(fields) = item else {
        return Err(ContractError::Value);
    };
    input::find(fields, Location::Body, name).ok_or(ContractError::Missing)
}

fn list<'a>(item: &'a Part<'a>, name: &str) -> Result<&'a [Part<'a>]> {
    let Part::Array(items) = field(item, name)? else {
        return Err(ContractError::Value);
    };
    Ok(items)
}

// Number of data members available for the array's logical capacity.
fn width(level: &str, n: usize) -> Result<u64> {
    let data = match level {
        "no_raid" if n == 1 => 1,
        "raid0" if n >= 2 => n,
        "raid1" if n >= 2 => 1,
        "raid5" if n >= 3 => n.saturating_sub(1),
        "raid6" if n >= 4 => n.saturating_sub(2),
        "raid10" if n >= 4 && n.is_multiple_of(2) => n / 2,
        _ => return Err(ContractError::Combination),
    };
    u64::try_from(data).map_err(|_| ContractError::Limit)
}

pub(super) fn raid(s: Subject<'_>, disks: &[DedicatedDisk<'_>]) -> Result<()> {
    inventory(s, disks)?;
    let arrays = nonempty(s, "raid_arrays")?;
    limit(arrays, 32)?;
    let mut used = [false; 128];
    for array in arrays {
        let ids = list(array, "disk_ids")?;
        change::ids(ids)?;
        width(field(array, "raid_level")?.text()?, ids.len())?;
        for entry in ids {
            let id = entry.integer()?;
            let index = disks
                .iter()
                .position(|d| i128::from(d.id) == id)
                .ok_or(ContractError::Scope)?;
            if core::mem::replace(used.get_mut(index).ok_or(ContractError::Limit)?, true) {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn installation(
    s: Subject<'_>,
    system: &ControlResponse<GetOS>,
    disks: &[DedicatedDisk<'_>],
) -> Result<()> {
    inventory(s, disks)?;
    let os = system.data()?;
    if number(s, "os_id")? != os.get(OS::ID)?.required()?
        || os
            .get(OS::TYPE_)?
            .required()?
            .inspect(|kind| matches!(kind, "rescue" | "unknown_type"))?
    {
        return Err(ContractError::Intent);
    }
    if let Presence::Value(max) = os.get(OS::HOSTNAME_MAX_LENGTH)?
        && max != 0
        && text(s, "hostname")?.len() > usize::try_from(max).map_err(|_| ContractError::Limit)?
    {
        return Err(ContractError::Limit);
    }
    for (field, key) in [
        (OS::REQUIRES_USER, "user_login"),
        (OS::REQUIRES_ADMIN_PASSWORD, "root_password"),
        (OS::REQUIRES_PANEL_PASSWORD, "panel_password"),
        (OS::REQUIRES_LICENSE, "license_offer_id"),
    ] {
        if os.get(field)?.required()? && s.get(key).is_none() {
            return Err(ContractError::Missing);
        }
    }
    credentials(s, &os)?;
    license(s, &os)?;
    if s.get("partitions").is_some() {
        partitions(s, &os, disks)?;
    }
    Ok(())
}

fn credentials(s: Subject<'_>, os: &View<'_, OS>) -> Result<()> {
    let keys = s.get("ssh_key_ids").is_some();
    if keys {
        nonempty(s, "ssh_key_ids")?;
        if !os.get(OS::ALLOW_SSH_KEYS)?.required()? {
            return Err(ContractError::Combination);
        }
    }
    let login = s.get("user_login");
    if let Some(user) = login {
        opaque(user.text()?)?;
    }
    let password = s.get("user_password").is_some();
    if password && login.is_none() || login.is_some() && !password && !keys {
        return Err(ContractError::Combination);
    }
    if !password && !keys && s.get("root_password").is_none() {
        return Err(ContractError::Intent);
    }
    Ok(())
}

fn license(s: Subject<'_>, os: &View<'_, OS>) -> Result<()> {
    let address = s.get("ip_id").is_some();
    if s.get("license_offer_id").is_none() {
        return if address {
            Err(ContractError::Combination)
        } else {
            Ok(())
        };
    }
    let expected = number(s, "license_offer_id")?;
    for offer in os.get(OS::LICENSE_OFFERS)?.required()?.iter() {
        let offer = offer?;
        if offer.get(Offer::ID)?.required()? == expected {
            let info = offer.get(Offer::LICENSE_INFO)?.required()?;
            if address != info.get(OfferLicenseInfo::BOUND_TO_IP)?.required()? {
                return Err(ContractError::Combination);
            }
            return Ok(());
        }
    }
    Err(ContractError::Scope)
}

fn partitions(s: Subject<'_>, os: &View<'_, OS>, disks: &[DedicatedDisk<'_>]) -> Result<()> {
    let parts = nonempty(s, "partitions")?;
    limit(parts, 128)?;
    if !os.get(OS::ALLOW_CUSTOM_PARTITIONING)?.required()? {
        return Err(ContractError::Intent);
    }
    if let Presence::Value(max) = os.get(OS::MAX_PARTITIONS)? {
        limit(
            parts,
            usize::try_from(max).map_err(|_| ContractError::Limit)?,
        )?;
    }
    let allowed = os.get(OS::ALLOWED_FILESYSTEMS)?.required()?;
    let mut used = [0u64; 128];
    for (i, part) in parts.iter().enumerate() {
        let fs = field(part, "file_system")?.text()?;
        if fs == "unknown"
            || !allowed
                .iter()
                .any(|entry| entry.and_then(|v| v.inspect(|v| v == fs)) == Ok(true))
        {
            return Err(ContractError::Combination);
        }
        let mount = field(part, "mount_point");
        if let Ok(Part::Text(path)) = mount {
            label(path)?;
            if !path.starts_with('/')
                || path.contains('\\')
                || *path != "/"
                    && path
                        .split('/')
                        .skip(1)
                        .any(|p| matches!(p, "" | "." | ".."))
            {
                return Err(ContractError::Value);
            }
            if parts
                .iter()
                .take(i)
                .any(|prev| field(prev, "mount_point").and_then(Part::text) == Ok(*path))
            {
                return Err(ContractError::Duplicate);
            }
        } else if !matches!(fs, "swap" | "efi" | "ntfs" | "fat32") {
            return Err(ContractError::Missing);
        }
        let connectors = list(part, "connectors")?;
        change::texts(connectors, 128, label)?;
        let count = width(field(part, "raid_level")?.text()?, connectors.len())?;
        let capacity =
            u64::try_from(field(part, "capacity")?.integer()?).map_err(|_| ContractError::Value)?;
        if capacity == 0 {
            return Err(ContractError::Value);
        }
        for item in connectors {
            let connector = item.text()?;
            let (index, disk) = disks
                .iter()
                .enumerate()
                .find(|(_, d)| d.connector == connector)
                .ok_or(ContractError::Scope)?;
            let sum = used.get_mut(index).ok_or(ContractError::Limit)?;
            *sum = sum
                .checked_add(capacity.div_ceil(count))
                .ok_or(ContractError::Limit)?;
            if *sum > disk.capacity {
                return Err(ContractError::Limit);
            }
        }
    }
    Ok(())
}
