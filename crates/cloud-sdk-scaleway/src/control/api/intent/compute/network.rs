use super::*;
use core::net::IpAddr;

pub(super) fn mac(value: &str) -> Result<()> {
    if value.len() == 17
        && value.split(':').count() == 6
        && value
            .split(':')
            .all(|segment| segment.len() == 2 && segment.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        Ok(())
    } else {
        Err(ContractError::Value)
    }
}

fn address(value: &str) -> Result<IpAddr> {
    value.parse().map_err(|_| ContractError::Value)
}

pub(super) fn cidr(value: &str) -> Result<()> {
    let (ip, prefix) = value.split_once('/').ok_or(ContractError::Value)?;
    width(prefix, address(ip)?.is_ipv4())
}

pub(super) fn confirm_range(want: Option<&str>, got: &Value) -> Result<acl::Network> {
    let observed = got.with_text(acl::Network::parse)??;
    let matches = match want {
        Some(text) => acl::Network::parse(text)? == observed,
        None => observed.is_any(),
    };
    matches.then_some(observed).ok_or(ContractError::Scope)
}

fn width(prefix: &str, ipv4: bool) -> Result<()> {
    let bits = crate::wire::scalar::parse_u32(prefix)?;
    if bits > if ipv4 { 32 } else { 128 } {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn ip(item: &Value, v6: bool) -> Result<IpAddr> {
    let actual = item.required("address")?.with_text(address)??;
    let v4 = actual.is_ipv4();
    if v6 && v4 {
        return Err(ContractError::Value);
    }
    for (field, expected) in [
        ("type", if v4 { "routed_ipv4" } else { "routed_ipv6" }),
        ("family", if v4 { "inet" } else { "inet6" }),
    ] {
        if let Some(node) = optional(item, field)?
            && node.with_text(|value| {
                matches!(value, "inet" | "inet6" | "routed_ipv4" | "routed_ipv6")
                    && value != expected
            })?
        {
            return Err(ContractError::Combination);
        }
    }
    if let Some(gateway) = optional(item, "gateway")?
        && gateway.with_text(address)??.is_ipv4() != v4
    {
        return Err(ContractError::Combination);
    }
    if let Some(mask) = optional(item, "netmask")? {
        mask.with_text(|value| {
            if v4 && let Ok(mask) = value.parse::<core::net::Ipv4Addr>() {
                let bits = mask.to_bits();
                if bits.leading_ones() == bits.count_ones() {
                    return Ok(());
                }
                return Err(ContractError::Value);
            }
            width(value.strip_prefix('/').unwrap_or(value), v4)
        })??;
    }
    if let Some(prefix) = optional(item, "prefix")? {
        prefix.with_text(|value| {
            cidr(value)?;
            let (base, bits) = value.split_once('/').ok_or(ContractError::Value)?;
            let delta = match (actual, address(base)?) {
                (IpAddr::V4(a), IpAddr::V4(b)) => (a.to_bits() ^ b.to_bits()).leading_zeros(),
                (IpAddr::V6(a), IpAddr::V6(b)) => (a.to_bits() ^ b.to_bits()).leading_zeros(),
                _ => return Err(ContractError::Combination),
            };
            if delta < crate::wire::scalar::parse_u32(bits)? {
                return Err(ContractError::Combination);
            }
            Ok(())
        })??;
    }
    Ok(actual)
}

pub(super) fn nic(item: &Value) -> Result<()> {
    check_text(item, &["mac_address"], mac)?;
    check_text(
        item,
        &["id", "server_id", "security_group_id", "private_network_id"],
        id,
    )?;
    for field in ["ip_ids", "ipam_ip_ids"] {
        check_array(item, field, |x| x.with_text(id)?)?;
    }
    Ok(())
}

pub(super) fn range(start: Option<i128>, end: Option<i128>) -> Result<()> {
    if [start, end]
        .into_iter()
        .flatten()
        .any(|port| !(0..=65535).contains(&port))
    {
        return Err(ContractError::Value);
    }
    if end.is_some() && (start.is_none() || start > end) {
        return Err(ContractError::Combination);
    }
    Ok(())
}

pub(super) fn rule(item: &Value) -> Result<()> {
    check_text(item, &["id"], id)?;
    check_text(
        item,
        &["ip_range", "source_ip_range", "destination_ip_range"],
        cidr,
    )?;
    let port = |field: &str| -> Result<_> {
        Ok(optional(item, field)?
            .map(validation::unsigned)
            .transpose()?
            .map(i128::from))
    };
    range(port("dest_port_from")?, port("dest_port_to")?)?;
    for field in ["source_ports", "destination_ports"] {
        if let Some(pair) = optional(item, field)? {
            range(
                Some(i128::from(validation::unsigned(pair.required("start")?)?)),
                Some(i128::from(validation::unsigned(pair.required("end")?)?)),
            )?;
        }
    }
    Ok(())
}
