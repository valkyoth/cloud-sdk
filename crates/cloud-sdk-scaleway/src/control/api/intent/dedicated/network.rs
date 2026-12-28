use super::*;

pub(super) fn read(s: Subject<'_>, key: &str, data: &Value) -> Result<()> {
    match key {
        rpn::GetRpnStatus::ID => {
            needed(data, "status")?;
            if data.required("status")?.with_text(|v| v == "operational")?
                && validation::unsigned(data.required("operations_left")?)? != 0
            {
                return Err(ContractError::Combination);
            }
        }
        rpn::ListRpnServerCapabilities::ID => {
            for item in page(data, "servers")? {
                needed(item, "zone")?;
                item.required("rpn_version")?;
            }
        }
        san::ListRpnSans::ID => {
            for item in page(data, "rpn_sans")? {
                storage(s, item)?;
            }
        }
        san::GetRpnSan::ID => {
            bind(s, data, "id", "rpn_san_id")?;
            storage(s, data)?;
        }
        san::ListIPs::ID | san::ListAvailableIPs::ID => {
            for item in complete(data, "ips")? {
                let kind = item.required("type")?;
                if let Some(filter) = s.query("type") {
                    echo(kind, filter)?;
                }
                let resource = kind.with_text(|name| match name {
                    "server_ip" => Ok("server"),
                    "rpnv2_subnet" => Ok("rpnv2_group"),
                    _ => Err(ContractError::Value),
                })??;
                id(item.required(resource)?)?;
                inventory::address(item.required("ip")?, "version")?;
            }
        }
        v1::ListRpnCapableSanServers::ID => {
            for server in page(data, "san_servers")? {
                san_server(s, server)?;
            }
        }
        v1::ListRpnCapableServers::ID | v2::ListRpnV2CapableResources::ID => {
            for server in page(data, "servers")? {
                inventory::server(s, server)?;
            }
        }
        v1::ListRpnGroups::ID | v2::ListRpnV2Groups::ID => {
            for item in page(data, "rpn_groups")? {
                group(s, item, key == v2::ListRpnV2Groups::ID)?;
            }
        }
        v1::GetRpnGroup::ID | v2::GetRpnV2Group::ID => {
            bind(s, data, "id", "group_id")?;
            group(s, data, key == v2::GetRpnV2Group::ID)?;
        }
        v1::ListRpnGroupMembers::ID | v1::ListRpnInvites::ID => {
            for item in page(data, "members")? {
                positive(item.required("group_id")?)?;
                needed(item, "status")?;
                if key == v1::ListRpnGroupMembers::ID {
                    bind(s, item, "group_id", "group_id")?;
                } else {
                    equal(item.required("status")?, "pending_invitation")?;
                }
                match (optional(item, "server")?, optional(item, "san_server")?) {
                    (Some(server), None) => inventory::server(s, server)?,
                    (None, Some(server)) => san_server(s, server)?,
                    (None, None) if key == v1::ListRpnInvites::ID => {}
                    _ => return Err(ContractError::Combination),
                }
            }
        }
        v2::ListRpnV2Members::ID => {
            for item in page(data, "members")? {
                member(s, item)?;
            }
        }
        v2::ListRpnV2GroupLogs::ID => {
            for log in page(data, "logs")? {
                needed(log, "action")?;
                needed(log, "status")?;
                if let Some(item) = optional(log, "group")? {
                    bind(s, item, "id", "group_id")?;
                    group(s, item, true)?;
                }
                if let Some(item) = optional(log, "member")? {
                    member(s, item)?;
                }
            }
        }
        _ => return Err(ContractError::Route),
    }
    Ok(())
}

pub(super) fn storage(s: Subject<'_>, item: &Value) -> Result<()> {
    id(item)?;
    owned(s, item)?;
    needed(item, "status")?;
    if let Some(offer) = optional(item, "offer")? {
        hardware::offer(offer)?;
        if let Some(value) = optional(item, "offer_id")?
            && positive(value)? != id(offer)?
        {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

fn san_server(s: Subject<'_>, item: &Value) -> Result<()> {
    id(item)?;
    needed(item, "zone")?;
    let sans = children(item, "sans", 128)?;
    unique(sans, "id")?;
    for san in sans {
        storage(s, san)?;
    }
    Ok(())
}

pub(super) fn group(s: Subject<'_>, item: &Value, v2: bool) -> Result<()> {
    id(item)?;
    owned(s, item)?;
    needed(item, "name")?;
    if v2 {
        needed(item, "status")?;
        if let Some(subnet) = optional(item, "subnet")? {
            let address = ip(subnet.required("address")?)?;
            let n = validation::unsigned(subnet.required("cidr")?)?;
            if n > if address.is_ipv4() { 32 } else { 128 } {
                return Err(ContractError::Value);
            }
            if let Some(gw) = optional(item, "gateway")? {
                let common = match (address, ip(gw)?) {
                    (IpAddr::V4(a), IpAddr::V4(b)) => (a.to_bits() ^ b.to_bits()).leading_zeros(),
                    (IpAddr::V6(a), IpAddr::V6(b)) => (a.to_bits() ^ b.to_bits()).leading_zeros(),
                    _ => return Err(ContractError::Scope),
                };
                if u64::from(common) < n {
                    return Err(ContractError::Scope);
                }
            }
        }
        if let Some(v1) = optional(item, "rpnv1_group")? {
            if !item.required("compatible_rpnv1")?.boolean()? {
                return Err(ContractError::Combination);
            }
            group(s, v1, false)?;
        }
    }
    Ok(())
}

fn member(s: Subject<'_>, item: &Value) -> Result<()> {
    id(item)?;
    needed(item, "status")?;
    if let Some(vlan) = optional(item, "vlan")?
        && !vlan.with_text(|v| {
            v.is_empty() || crate::wire::scalar::parse_u32(v).is_ok_and(|n| n <= 3967)
        })?
    {
        return Err(ContractError::Value);
    }
    let kind = if let Some(server) = optional(item, "server")? {
        inventory::server(s, server)?;
        "server"
    } else {
        group(s, item.required("rpnv1_group")?, false)?;
        "rpnv1_group"
    };
    if let Some(filter) = s.query("type")
        && filter.text()? != kind
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}
