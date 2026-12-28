use super::api::*;
use super::*;

pub(super) fn read(s: Subject<'_>, key: &str, data: &Value) -> Result<()> {
    match key {
        ListFailoverIPs::ID => {
            for item in page(data, "failover_ips")? {
                failover(s, item)?;
            }
        }
        GetFailoverIP::ID => {
            bind(s, data, "id", "ip_id")?;
            failover(s, data)?;
        }
        ListOffers::ID | ListSubscribableServerOptions::ID => {
            let name = if key == ListOffers::ID {
                "offers"
            } else {
                "server_options"
            };
            for offer in page(data, name)? {
                hardware::offer(offer)?;
                for (filter, kind) in [
                    ("is_failover_ip", "failover_ip_info"),
                    ("is_failover_block", "failover_block_info"),
                    ("is_rpn_san", "san_info"),
                ] {
                    if matches!(s.query(filter), Some(Part::Bool(true)))
                        && optional(offer, kind)?.is_none()
                    {
                        return Err(ContractError::Scope);
                    }
                }
            }
        }
        GetOffer::ID => {
            bind(s, data, "id", "offer_id")?;
            hardware::offer(data)?;
        }
        GetOrderedService::ID => {
            bind(s, data, "id", "ordered_service_id")?;
            service(data)?;
        }
        ListServices::ID => {
            for item in page(data, "services")? {
                service(item)?;
            }
        }
        ListOS::ID => {
            for os in page(data, "os")? {
                hardware::os(os)?;
                if let Some(kind) = s.query("type") {
                    echo(os.required("type")?, kind)?;
                }
            }
        }
        GetOS::ID => {
            bind(s, data, "id", "os_id")?;
            hardware::os(data)?;
        }
        GetRemainingQuota::ID => {
            for (total, left) in [
                ("failover_ip_quota", "failover_ip_remaining_quota"),
                ("failover_block_quota", "failover_block_remaining_quota"),
            ] {
                if validation::unsigned(data.required(left)?)?
                    > validation::unsigned(data.required(total)?)?
                {
                    return Err(ContractError::Value);
                }
            }
        }
        ListServers::ID => {
            for item in page(data, "servers")? {
                server(s, item)?;
            }
        }
        GetServer::ID => {
            bind(s, data, "id", "server_id")?;
            server(s, data)?;
        }
        GetServerBackup::ID => backup(data)?,
        GetBMCAccess::ID => bmc(data)?,
        ListServerDisks::ID => hardware::disks(array(data, "disks", 100)?)?,
        ListServerEvents::ID => {
            let events = array(data, "events", 100)?;
            unique(events, "event_id")?;
            for event in events {
                needed(event, "description")?;
                event.required("date")?;
            }
        }
        GetServerInstall::ID => install(data)?,
        GetServerDefaultPartitioning::ID => hardware::partitions(array(data, "partitions", 128)?)?,
        GetRaid::ID => hardware::raid(data)?,
        GetRescue::ID => rescue(data)?,
        _ => return Err(ContractError::Route),
    }
    Ok(())
}

pub(super) fn service(data: &Value) -> Result<()> {
    id(data)?;
    needed(data, "provisioning_status")?;
    if let Some(offer) = optional(data, "offer")? {
        hardware::offer(offer)?;
    }
    Ok(())
}

pub(super) fn server(s: Subject<'_>, data: &Value) -> Result<()> {
    id(data)?;
    owned(s, data)?;
    needed(data, "status")?;
    if let Locality::Zonal(zone) = s.destination.locality() {
        equal(data.required("zone")?, zone.as_str())?;
    } else {
        needed(data, "zone")?;
    }
    if let Some(item) = optional(data, "offer")? {
        hardware::offer(item)?;
    }
    for key in ["os", "rescue_os"] {
        if let Some(os) = optional(data, key)? {
            hardware::os(os)?;
        }
    }
    hardware::options(data)?;
    for tag in children(data, "tags", 128)? {
        tag.with_text(label)??;
    }
    for iface in children(data, "interfaces", 64)? {
        for addr in children(iface, "ips", 256)? {
            address(addr, "version")?;
        }
    }
    Ok(())
}

pub(super) fn address(data: &Value, version: &str) -> Result<()> {
    let v4 = ip(data.required("address")?)?.is_ipv4();
    if let Some(v) = optional(data, version)? {
        equal(v, if v4 { "ipv4" } else { "ipv6" })?;
    }
    if let Some(cidr) = optional(data, "cidr")?
        && validation::unsigned(cidr)? > if v4 { 32 } else { 128 }
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn failover(s: Subject<'_>, item: &Value) -> Result<()> {
    id(item)?;
    address(item, "ip_version")?;
    if let Some(block) = optional(item, "block")? {
        id(block)?;
        address(block, "ip_version")?;
        children(block, "nameservers", 16)?;
    }
    let server = optional(item, "server_id")?;
    if let Some(server) = server {
        positive(server)?;
        if matches!(s.query("only_available"), Some(Part::Bool(true))) {
            return Err(ContractError::Scope);
        }
    }
    if let Some(zone) = optional(item, "server_zone")? {
        if server.is_none() {
            return Err(ContractError::Combination);
        }
        needed(item, "server_zone")?;
        // Failover may be assigned to a server in a different zone.
        zone.with_text(|name| Zone::parse(name).map_err(|_| ContractError::Value))??;
    }
    Ok(())
}

pub(super) fn backup(data: &Value) -> Result<()> {
    id(data)?;
    needed(data, "status")?;
    for (total, used) in [
        ("quota_files", "quota_files_used"),
        ("quota_space", "quota_space_used"),
    ] {
        if let (Some(a), Some(b)) = (optional(data, total)?, optional(data, used)?)
            && validation::unsigned(b)? > validation::unsigned(a)?
        {
            return Err(ContractError::Value);
        }
    }
    Ok(())
}

pub(super) fn install(data: &Value) -> Result<()> {
    positive(data.required("os_id")?)?;
    needed(data, "status")?;
    hardware::partitions(children(data, "partitions", 128)?)?;
    for key in children(data, "ssh_key_ids", 128)? {
        key.with_text(opaque)??;
    }
    Ok(())
}

pub(super) fn rescue(data: &Value) -> Result<()> {
    positive(data.required("os_id")?)?;
    if !data
        .required("protocol")?
        .with_text(|v| matches!(v, "ssh" | "vnc"))?
    {
        return Err(ContractError::Value);
    }
    needed(data, "login")?;
    needed(data, "password")
}

pub(super) fn bmc(data: &Value) -> Result<()> {
    let ready = data.required("status")?.with_text(|s| match s {
        "created" => Ok(true),
        "creating" | "deleting" | "unknown" => Ok(false),
        _ => Err(ContractError::Value),
    })??;
    if ready {
        needed(data, "login")?;
        needed(data, "password")?;
        optional(data, "expires_at")?.ok_or(ContractError::Missing)?;
    }
    if let Some(url) = optional(data, "url")? {
        if !url.with_text(|url| {
            if url.is_empty() && !ready {
                return true;
            }
            let Some(host) = url
                .strip_prefix("https://")
                .and_then(|u| u.split(['/', '?']).next())
            else {
                return false;
            };
            !host.is_empty()
                && !host.contains('@')
                && !url.contains(['\\', '#'])
                && !url.contains(char::is_whitespace)
                && !url.contains(char::is_control)
        })? {
            return Err(ContractError::Value);
        }
    } else if ready {
        return Err(ContractError::Missing);
    }
    Ok(())
}
