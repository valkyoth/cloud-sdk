use super::*;

// Offer -> OS -> license offers and nested server options are recursive.
// Bound fan-out here; the JSON decoder also caps depth and total allocation.
pub(super) fn offer(item: &Value) -> Result<()> {
    id(item)?;
    needed(item, "name")?;
    if let Some(info) = optional(item, "server_info")? {
        for name in ["disks", "memories", "persistent_memories"] {
            for device in children(info, name, 128)? {
                positive(device.required("capacity")?)?;
            }
        }
        for cpu in children(info, "cpus", 64)? {
            positive(cpu.required("core_count")?)?;
            if let Some(threads) = optional(cpu, "thread_count")?
                && validation::unsigned(threads)?
                    < validation::unsigned(cpu.required("core_count")?)?
            {
                return Err(ContractError::Value);
            }
        }
        for controller in children(info, "raid_controllers", 16)? {
            needed(controller, "model")?;
            children(controller, "raid_level", 16)?;
        }
    }
    for kind in [
        "server_info",
        "service_level_info",
        "failover_ip_info",
        "failover_block_info",
    ] {
        if let Some(info) = optional(item, kind)? {
            if let Some(fee) = optional(info, "onetime_fees")? {
                offer(fee)?;
            }
            for option in children(info, "available_options", 128)? {
                offer(option)?;
            }
        }
    }
    for system in children(item, "available_os", 256)? {
        os(system)?;
    }
    for commitment in children(item, "commitments", 64)? {
        positive(commitment.required("value")?)?;
    }
    Ok(())
}

pub(super) fn options(item: &Value) -> Result<()> {
    for option in children(item, "options", 128)? {
        offer(option.required("offer")?)?;
        options(option)?;
    }
    Ok(())
}

pub(super) fn os(item: &Value) -> Result<()> {
    id(item)?;
    needed(item, "name")?;
    for license in children(item, "license_offers", 128)? {
        offer(license)?;
    }
    children(item, "allowed_filesystems", 64)?;
    Ok(())
}

pub(super) fn disks(devices: &[Value]) -> Result<()> {
    unique(devices, "id")?;
    for (i, disk) in devices.iter().enumerate() {
        needed(disk, "connector")?;
        positive(disk.required("capacity")?)?;
        disk.required("connector")?.with_text(|name| {
            for prior in devices.iter().take(i) {
                if prior.required("connector")?.with_text(|s| s == name)? {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        })??;
    }
    Ok(())
}

pub(super) fn partitions(items: &[Value]) -> Result<()> {
    for part in items {
        needed(part, "file_system")?;
        part.required("capacity")?;
        for connector in children(part, "connectors", 128)? {
            connector.with_text(label)??;
        }
    }
    Ok(())
}

pub(super) fn raid(data: &Value) -> Result<()> {
    let arrays = array(data, "raid_arrays", 32)?;
    let mut ids = [0u64; 128];
    let mut n = 0usize;
    for set in arrays {
        needed(set, "raid_level")?;
        let devices = array(set, "disks", 128)?;
        if devices.is_empty() {
            return Err(ContractError::Missing);
        }
        disks(devices)?;
        for disk in devices {
            let device = id(disk)?;
            if ids.contains(&device) {
                return Err(ContractError::Duplicate);
            }
            *ids.get_mut(n).ok_or(ContractError::Limit)? = device;
            n = n.saturating_add(1);
        }
    }
    Ok(())
}
