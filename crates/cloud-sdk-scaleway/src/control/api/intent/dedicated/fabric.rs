use super::change::{nonempty, number, text, values};
use super::*;
use core::net::Ipv6Addr;

pub(super) fn request(s: Subject<'_>, key: &str, change: Change<'_>) -> Result<()> {
    match (key, change) {
        (
            ipv6::CreateIPv6Block::ID,
            Change::Order {
                remaining: 1,
                outstanding: 0,
            },
        ) => {}
        (san::CreateRpnSan::ID, approval) => change::order(approval, 1)?,
        (
            ipv6::DeleteIPv6Block::ID
            | san::DeleteRpnSan::ID
            | v1::DeleteRpnGroup::ID
            | v2::DeleteRpnV2Group::ID,
            Change::Terminate,
        ) => {}
        (ipv6::UpdateIPv6Block::ID, Change::Delegate) => {
            let servers = values(s, "nameservers")?;
            if servers.len() == 1 {
                return Err(ContractError::Combination);
            }
            change::texts(servers, 5, nameserver)?;
            for (i, item) in servers.iter().enumerate() {
                let name = item.text()?.trim_end_matches('.');
                if servers
                    .iter()
                    .take(i)
                    .any(|p| p.text().is_ok_and(|v| same_dns(v, name)))
                {
                    return Err(ContractError::Duplicate);
                }
            }
        }
        (
            ipv6::CreateIPv6BlockSubnet::ID,
            Change::Subnet {
                id,
                network,
                prefix,
                remaining,
            },
        ) => {
            if number(s, "block_id")? != id {
                return Err(ContractError::Scope);
            }
            let (address, length) = subnet(s)?;
            if remaining == 0 {
                return Err(ContractError::Intent);
            }
            // Pinned SDK: a /48 delegates server /56s; only a /56 can
            // delegate failover /64s. Containment alone is not sufficient.
            if !matches!((prefix, length), (48, 56) | (56, 64))
                || network.to_bits().trailing_zeros() < 128u32.saturating_sub(u32::from(prefix))
                || (network.to_bits() ^ address.to_bits()).leading_zeros() < u32::from(prefix)
            {
                return Err(ContractError::Scope);
            }
        }
        (san::AddIP::ID, Change::GrantSan(storage, available)) => {
            access_list(s, storage, available.data()?)?;
        }
        (san::RemoveIP::ID, Change::RevokeSan(storage, attached)) => {
            access_list(s, storage, attached.data()?)?;
        }
        (v1::CreateRpnGroup::ID, Change::Connect)
        | (v1::UpdateRpnGroupName::ID | v2::UpdateRpnV2GroupName::ID, Change::RenameGroup) => {}
        (v1::AddRpnGroupMembers::ID, Change::Connect) => {
            if values(s, "server_ids")?.is_empty() && values(s, "san_server_ids")?.is_empty() {
                return Err(ContractError::Missing);
            }
        }
        (
            v1::DeleteRpnGroupMembers::ID | v1::LeaveRpnGroup::ID | v2::DeleteRpnV2Members::ID,
            Change::Disconnect,
        ) => {
            nonempty(s, "member_ids")?;
        }
        (v2::UpdateRpnV2VlanForMembers::ID, Change::Vlan(group, page)) => {
            active_v2(s, group)?;
            let members = page
                .data()?
                .get(v2::ListRpnV2MembersResponse::MEMBERS)?
                .required()?;
            for entry in nonempty(s, "member_ids")? {
                let expected = entry.integer()?;
                let mut found = false;
                for member in members.iter() {
                    let member = member?;
                    if i128::from(member.get(v2::RpnV2Member::ID)?.required()?) == expected {
                        found = member
                            .get(v2::RpnV2Member::STATUS)?
                            .required()?
                            .inspect(|v| v == "active")?;
                        break;
                    }
                }
                if !found {
                    return Err(ContractError::Intent);
                }
            }
        }
        (v1::RpnGroupInvite::ID, Change::InviteExternal) => {
            nonempty(s, "server_ids")?;
        }
        (v1::AcceptRpnInvite::ID, Change::AcceptInvite(observed, group))
        | (v1::RefuseRpnInvite::ID, Change::RejectInvite(observed, group)) => {
            let expected = number(s, "member_id")?;
            let page = observed.data()?;
            for item in page
                .get(v1::ListRpnInvitesResponse::MEMBERS)?
                .required()?
                .iter()
            {
                let member = item?;
                if member.get(v1::RpnGroupMember::ID)?.required()? == expected
                    && member.get(v1::RpnGroupMember::GROUP_ID)?.required()? == group
                    && member
                        .get(v1::RpnGroupMember::STATUS)?
                        .required()?
                        .inspect(|s| s == "pending_invitation")?
                {
                    return Ok(());
                }
            }
            return Err(ContractError::Intent);
        }
        (v2::CreateRpnV2Group::ID, Change::Connect) => {
            if !matches!(text(s, "type")?, "standard" | "qinq") {
                return Err(ContractError::Value);
            }
        }
        (v2::AddRpnV2Members::ID, Change::Connect) => {
            nonempty(s, "servers")?;
        }
        (v2::EnableRpnV2GroupCompatibility::ID, Change::Bridge(group, other)) => {
            let first = other.data()?;
            change::account(
                s,
                first.get(v1::RpnGroup::ORGANIZATION_ID)?.required()?,
                first.get(v1::RpnGroup::PROJECT_ID)?.required()?,
            )?;
            if active_v2(s, group)?
                || !first.get(v1::RpnGroup::ACTIVE)?.required()?
                || number(s, "rpnv1_group_id")? != first.get(v1::RpnGroup::ID)?.required()?
            {
                return Err(ContractError::Intent);
            }
        }
        (v2::DisableRpnV2GroupCompatibility::ID, Change::Unbridge(group)) => {
            if !active_v2(s, group)? {
                return Err(ContractError::Intent);
            }
        }
        _ => return Err(ContractError::Intent),
    }
    Ok(())
}

pub(super) fn subnet(s: Subject<'_>) -> Result<(Ipv6Addr, u8)> {
    let addr: Ipv6Addr = text(s, "address")?
        .parse()
        .map_err(|_| ContractError::Value)?;
    let len = u8::try_from(number(s, "cidr")?).map_err(|_| ContractError::Value)?;
    if len > 128 || addr.to_bits().trailing_zeros() < 128u32.saturating_sub(u32::from(len)) {
        return Err(ContractError::Value);
    }
    Ok((addr, len))
}

pub(super) fn nameserver(v: &str) -> Result<()> {
    if v.parse::<IpAddr>().is_ok() {
        Ok(())
    } else {
        change::dns(v)
    }
}

pub(super) fn same_dns(a: &str, b: &str) -> bool {
    let a = a.trim_end_matches('.');
    let b = b.trim_end_matches('.');
    match (a.parse::<IpAddr>(), b.parse::<IpAddr>()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a.eq_ignore_ascii_case(b),
    }
}

fn active_v2(s: Subject<'_>, group: &ControlResponse<v2::GetRpnV2Group>) -> Result<bool> {
    use v2::RpnV2Group as Group;
    let group = group.data()?;
    change::account(
        s,
        group.get(Group::ORGANIZATION_ID)?.required()?,
        group.get(Group::PROJECT_ID)?.required()?,
    )?;
    if number(s, "group_id")? != group.get(Group::ID)?.required()? {
        return Err(ContractError::Scope);
    }
    if !group
        .get(Group::STATUS)?
        .required()?
        .inspect(|v| v == "active")?
    {
        return Err(ContractError::Intent);
    }
    group.get(Group::COMPATIBLE_RPNV1)?.required()
}

fn access_list(
    s: Subject<'_>,
    storage: &ControlResponse<san::GetRpnSan>,
    list: View<'_, san::ListIPsResponse>,
) -> Result<()> {
    use san::RpnSan;
    let san = storage.data()?;
    change::account(
        s,
        san.get(RpnSan::ORGANIZATION_ID)?.required()?,
        san.get(RpnSan::PROJECT_ID)?.required()?,
    )?;
    if number(s, "rpn_san_id")? != san.get(RpnSan::ID)?.required()? {
        return Err(ContractError::Scope);
    }
    if !san
        .get(RpnSan::STATUS)?
        .required()?
        .inspect(|v| v == "active")?
    {
        return Err(ContractError::Intent);
    }
    let ips = list.get(san::ListIPsResponse::IPS)?.required()?;
    for entry in nonempty(s, "ip_ids")? {
        let expected = entry.integer()?;
        let mut found = false;
        for item in ips.iter() {
            let ip = item?.get(san::RpnSanIP::IP)?.required()?;
            if i128::from(ip.get(san::IP::IP_ID)?.required()?) == expected {
                if found {
                    return Err(ContractError::Duplicate);
                }
                found = true;
            }
        }
        if !found {
            return Err(ContractError::Intent);
        }
    }
    Ok(())
}
