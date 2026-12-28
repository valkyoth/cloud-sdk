use super::*;
use alloc::vec::Vec;

const DISKS: usize = 32;
const PARTITIONS: usize = 128;
const TOTAL: usize = 256;

// A grow-to-fill partition is terminal and must leave some usable capacity.
// Never silently wrap the sum, even for an observed layout without a ceiling.
#[derive(Default)]
struct Extents {
    number: u64,
    bytes: u64,
    full: bool,
}

impl Extents {
    fn add(&mut self, number: u64, size: u64, grow: bool, capacity: u64) -> Result<()> {
        if self.full || number <= self.number || number > 128 || (size == 0) != grow {
            return Err(ContractError::Value);
        }
        let bytes = self.bytes.checked_add(size).ok_or(ContractError::Limit)?;
        if bytes > capacity || (grow && bytes == capacity) {
            return Err(ContractError::Limit);
        }
        *self = Self {
            number,
            bytes,
            full: grow,
        };
        Ok(())
    }
}

fn number(text: &str) -> bool {
    !text.is_empty()
        && text.bytes().all(|b| b.is_ascii_digit())
        && (!text.starts_with('0') || text == "0")
}

fn device(value: &str) -> Result<()> {
    label(value, 64)?;
    if let Some(s) = value.strip_prefix("/dev/sd")
        && !s.is_empty()
        && s.bytes().all(|b| b.is_ascii_lowercase())
    {
        return Ok(());
    }
    if let Some((controller, namespace)) = value
        .strip_prefix("/dev/nvme")
        .and_then(|v| v.split_once('n'))
        && number(controller)
        && number(namespace)
        && namespace != "0"
    {
        return Ok(());
    }
    Err(ContractError::Value)
}

fn add<'a>(items: &mut Vec<&'a str>, value: &'a str) -> Result<()> {
    if items.len() >= TOTAL {
        return Err(ContractError::Limit);
    }
    if items.contains(&value) {
        return Err(ContractError::Duplicate);
    }
    items
        .try_reserve(1)
        .map_err(|_| ContractError::Allocation)?;
    items.push(value);
    Ok(())
}

pub(super) fn request(s: Subject<'_>, capacities: &[MetalDisk<'_>]) -> Result<()> {
    let schema = object(
        s,
        s.get("partitioning_schema").ok_or(ContractError::Missing)?,
    )?;
    let disks = array(schema, "disks", DISKS)?;
    if disks.is_empty() {
        return Err(ContractError::Missing);
    }
    if disks.len() != capacities.len() {
        return Err(ContractError::Scope);
    }
    let mut names = Vec::new();
    let mut count = 0usize;
    for (record, expected) in disks.iter().zip(capacities) {
        let disk = object(s, record)?;
        let name = required(disk, "device")?;
        device(name)?;
        add(&mut names, name)?;
        if name != expected.device {
            return Err(ContractError::Scope);
        }
        let parts = array(disk, "partitions", PARTITIONS)?;
        if parts.is_empty() {
            return Err(ContractError::Missing);
        }
        count = count
            .checked_add(parts.len())
            .filter(|n| *n <= TOTAL)
            .ok_or(ContractError::Limit)?;
        let mut extents = Extents::default();
        for part in parts {
            let part = object(s, part)?;
            if required(part, "label")? == "unknown_partition_label" {
                return Err(ContractError::Value);
            }
            let Some(Part::Unsigned(index)) = part.get("number") else {
                return Err(ContractError::Missing);
            };
            let grow = matches!(part.get("use_all_available_space"), Some(Part::Bool(true)));
            let size = match part.get("size") {
                Some(Part::Unsigned(n)) => *n,
                None if grow => 0,
                _ => return Err(ContractError::Missing),
            };
            extents.add(*index, size, grow, expected.bytes)?;
        }
    }
    links(schema, disks)
}

// Resolve an exact partition on a reviewed disk. In particular nvme0n1p2
// refers to partition 2, not to an arbitrary device ending in the digit 2.
fn resolve(s: Subject<'_>, disks: &[Part<'_>], path: &str) -> Result<()> {
    label(path, 80)?;
    for item in disks {
        let disk = object(s, item)?;
        let base = required(disk, "device")?;
        let Some(suffix) = path.strip_prefix(base) else {
            continue;
        };
        let suffix = if base.starts_with("/dev/nvme") {
            let Some(value) = suffix.strip_prefix('p') else {
                continue;
            };
            value
        } else {
            suffix
        };
        if !number(suffix) {
            continue;
        }
        let n = suffix.parse::<u64>().map_err(|_| ContractError::Value)?;
        for part in array(disk, "partitions", PARTITIONS)? {
            if matches!(object(s,part)?.get("number"),Some(Part::Unsigned(index)) if *index==n) {
                return Ok(());
            }
        }
    }
    Err(ContractError::Scope)
}

fn links<'a>(s: Subject<'a>, disks: &[Part<'_>]) -> Result<()> {
    let mut used = Vec::new();
    let mut arrays = Vec::new();
    for raid in array(s, "raids", 32)? {
        let raid = object(s, raid)?;
        let name = required(raid, "name")?;
        if !name.strip_prefix("/dev/md").is_some_and(number) || name.len() > 32 {
            return Err(ContractError::Value);
        }
        add(&mut arrays, name)?;
        let devices = members(raid, disks, &mut used)?;
        match required(raid, "level")? {
            "raid_level_0" | "raid_level_1" if devices >= 2 => {}
            "raid_level_5" if devices >= 3 => {}
            "raid_level_6" if devices >= 4 => {}
            "raid_level_10" if devices >= 4 && devices.is_multiple_of(2) => {}
            _ => return Err(ContractError::Combination),
        }
    }
    let mut pools = Vec::new();
    if let Some(zfs) = s.get("zfs") {
        for pool in array(object(s, zfs)?, "pools", 32)? {
            let pool = object(s, pool)?;
            let name = required(pool, "name")?;
            crate::identity::ResourceName::new(name).map_err(|_| ContractError::Value)?;
            add(&mut pools, name)?;
            let devices = members(pool, disks, &mut used)?;
            match required(pool, "type")? {
                "no_raid" if devices > 0 => {}
                "mirror" | "raidz1" if devices >= 2 => {}
                "raidz2" if devices >= 3 => {}
                _ => return Err(ContractError::Combination),
            }
            for field in ["options", "filesystem_options"] {
                strings(pool, field, 64, |value| label(value, 256))?;
            }
        }
    }
    let mut mounts = Vec::new();
    for fs in array(s, "filesystems", TOTAL)? {
        let fs = object(s, fs)?;
        let name = required(fs, "device")?;
        if !arrays.contains(&name) {
            resolve(s, disks, name)?;
        }
        add(&mut used, name)?;
        match required(fs, "format")? {
            "unknown_format" => return Err(ContractError::Value),
            "swap" if matches!(fs.get("mountpoint"), None | Some(Part::Text("" | "none"))) => {
                continue;
            }
            _ => {}
        }
        let path = required(fs, "mountpoint")?;
        label(path, 255)?;
        if path != "/"
            && !path
                .strip_prefix('/')
                .is_some_and(|p| p.split('/').all(|c| !matches!(c, "" | "." | "..")))
        {
            return Err(ContractError::Value);
        }
        add(&mut mounts, path)?;
    }
    if !mounts.contains(&"/") && pools.is_empty() {
        return Err(ContractError::Missing);
    }
    Ok(())
}

fn members<'a>(s: Subject<'a>, disks: &[Part<'_>], used: &mut Vec<&'a str>) -> Result<usize> {
    let members = array(s, "devices", DISKS)?;
    for member in members {
        let path = member.text()?;
        resolve(s, disks, path)?;
        add(used, path)?;
    }
    Ok(members.len())
}

/// A returned layout is observation only. A later install must validate
/// the actual request again against current physical disk capacities.
pub(super) fn observed(value: &Value) -> Result<()> {
    let disks = value.required("disks")?.array()?;
    if disks.is_empty() {
        return Err(ContractError::Missing);
    }
    if disks.len() > DISKS {
        return Err(ContractError::Limit);
    }
    let mut count = 0usize;
    for (index, disk) in disks.iter().enumerate() {
        let name = disk.required("device")?;
        name.with_text(device)??;
        for previous in disks.iter().take(index) {
            let seen = previous.required("device")?;
            if name.with_text(|name| seen.with_text(|s| s == name))?? {
                return Err(ContractError::Duplicate);
            }
        }
        let parts = disk.required("partitions")?.array()?;
        if parts.is_empty() {
            return Err(ContractError::Missing);
        }
        if parts.len() > PARTITIONS {
            return Err(ContractError::Limit);
        }
        count = count
            .checked_add(parts.len())
            .filter(|n| *n <= TOTAL)
            .ok_or(ContractError::Limit)?;
        let mut extents = Extents::default();
        for part in parts {
            let number = part.required("number")?.unsigned()?;
            let grow = part
                .get("use_all_available_space")?
                .map(Value::boolean)
                .transpose()?
                .unwrap_or(false);
            let size = part
                .get("size")?
                .map(validation::unsigned)
                .transpose()?
                .unwrap_or(0);
            extents.add(number, size, grow, u64::MAX)?;
        }
    }
    Ok(())
}
