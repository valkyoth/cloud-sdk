use super::*;
use core::net::IpAddr;

pub(super) fn public(value: &str, ipv6: bool) -> Result<IpAddr> {
    let literal = value
        .strip_suffix(if ipv6 { "/128" } else { "/32" })
        .unwrap_or(value);
    let ip = routing::ip(literal, ipv6)?;
    let private = match ip {
        IpAddr::V4(v) => {
            v.is_private()
                || v.is_link_local()
                || v.is_broadcast()
                || matches!(v.octets(), [0 | 240..=255, ..] | [100, 64..=127, ..])
        }
        IpAddr::V6(v) => v.is_unique_local() || v.is_unicast_link_local(),
    };
    if private || ip.is_unspecified() || ip.is_loopback() || ip.is_multicast() {
        return Err(ContractError::Value);
    }
    Ok(ip)
}

fn private(value: &str, ipv6: bool) -> Result<(IpAddr, u32)> {
    let (ip, n) = if value.contains('/') {
        routing::split(value, ipv6)?
    } else {
        (routing::ip(value, ipv6)?, if ipv6 { 128 } else { 32 })
    };
    if ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        || matches!(ip, IpAddr::V4(v) if v.is_broadcast())
    {
        return Err(ContractError::Value);
    }
    Ok((ip, n))
}

pub(super) fn bgp(local: &str, peer: &str, ipv6: bool) -> Result<()> {
    let (a, n) = private(local, ipv6)?;
    let (b, m) = private(peer, ipv6)?;
    let (bits, common) = match (a, b) {
        (IpAddr::V4(a), IpAddr::V4(b)) => (32, (u32::from(a) ^ u32::from(b)).leading_zeros()),
        (IpAddr::V6(a), IpAddr::V6(b)) => (128, (u128::from(a) ^ u128::from(b)).leading_zeros()),
        _ => return Err(ContractError::Value),
    };
    if a == b || n != m || n == 0 || n < bits && common < n {
        return Err(ContractError::Combination);
    }
    Ok(())
}

fn gateway(s: Subject<'_>, r: &InterlinkReview<'_>) -> Result<()> {
    let (offer, network, zone) = r.gateway.ok_or(ContractError::Intent)?;
    if text(s, "gateway_type")? != Some(offer)
        || text(s, "private_network_id")? != Some(network.as_str())
        || zone.map(Zone::as_str) != text(s, "zone")?
        || zone
            .map(Zone::region)
            .is_some_and(|z| Some(z) != region(s).ok())
    {
        return Err(ContractError::Scope);
    }
    let (a, b) = if let Some(config) = s.get("public_tunnel_config") {
        if let Some(single) = nested(Some(config), "single_ipv4_tunnel") {
            (nested_text(Some(single), "ipam_id")?, None)
        } else if let Some(single) = nested(Some(config), "single_ipv6_tunnel") {
            (None, nested_text(Some(single), "ipam_id")?)
        } else {
            dual(nested(Some(config), "dual_ipv4v6_tunnel"))?
        }
    } else {
        dual(s.get("public_config"))?
    };
    let ids = [
        a,
        b,
        text(s, "ipam_private_ipv4_id")?,
        text(s, "ipam_private_ipv6_id")?,
    ];
    if ids != r.ipam.map(|id| id.map(ResourceId::as_str)) {
        return Err(ContractError::Scope);
    }
    distinct(&ids)
}

fn dual<'a>(config: Option<&Part<'a>>) -> Result<(Option<&'a str>, Option<&'a str>)> {
    let Some(config) = config else {
        return Err(ContractError::Combination);
    };
    Ok((
        nested_text(Some(config), "ipam_ipv4_id")?,
        nested_text(Some(config), "ipam_ipv6_id")?,
    ))
}

pub(super) fn distinct(ids: &[Option<&str>]) -> Result<()> {
    for (i, id) in ids.iter().enumerate() {
        if id.is_some() && ids.iter().take(i).any(|p| p == id) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

pub(super) fn suites(
    ike: bool,
    encryption: &str,
    integrity: Option<&str>,
    group: Option<&str>,
) -> Result<()> {
    string(encryption)?;
    if encryption == "unknown_encryption"
        || integrity == Some("unknown_integrity")
        || group == Some("unknown_dhgroup")
    {
        return Err(ContractError::Value);
    }
    let plain = matches!(encryption, "aes128" | "aes192" | "aes256");
    let combined = encryption.ends_with("gcm")
        || encryption.ends_with("ccm")
        || encryption == "chacha20poly1305";
    if ike && group.is_none() || plain && integrity.is_none() || combined && integrity.is_some() {
        return Err(ContractError::Combination);
    }
    Ok(())
}

fn proposals(part: Option<&Part<'_>>, ike: bool) -> Result<()> {
    let Some(Part::Array(items)) = part else {
        return Ok(());
    };
    if !(1..=32).contains(&items.len()) {
        return Err(ContractError::Limit);
    }
    let mut seen = alloc::vec::Vec::new();
    seen.try_reserve_exact(items.len())
        .map_err(|_| ContractError::Allocation)?;
    for item in items {
        let suite = (
            nested_text(Some(item), "encryption")?.ok_or(ContractError::Missing)?,
            nested_text(Some(item), "integrity")?,
            nested_text(Some(item), "dh_group")?,
        );
        suites(ike, suite.0, suite.1, suite.2)?;
        if seen.contains(&suite) {
            return Err(ContractError::Duplicate);
        }
        seen.push(suite);
    }
    Ok(())
}

fn secret(s: Subject<'_>, op: &str, r: &InterlinkReview<'_>) -> Result<()> {
    let (secret, revision) = if let Some(obj) = s.get("secret") {
        let id = nested_text(Some(obj), "id")?.ok_or(ContractError::Missing)?;
        (Some(id), nested(Some(obj), "revision"))
    } else if op == "CreateConnection" {
        return if r.generate && r.secret.is_none() {
            Ok(())
        } else {
            Err(ContractError::Intent)
        };
    } else {
        let secret = text(s, "secret_id")?;
        let revision = s.get("secret_revision");
        if revision.is_none() {
            return if secret.is_none() {
                Ok(())
            } else {
                Err(ContractError::Combination)
            };
        }
        (secret, revision)
    };
    let (approved, version) = r.secret.ok_or(ContractError::Intent)?;
    if r.generate
        || approved.map(ResourceId::as_str) != secret
        || version.map(i128::from) != revision.map(Part::integer).transpose()?
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn connection(s: Subject<'_>, r: &InterlinkReview<'_>) -> Result<()> {
    let (vpn, customer, ipv6) = r.tunnel.ok_or(ContractError::Intent)?;
    if vpn == customer
        || Some(vpn.as_str()) != text(s, "vpn_gateway_id")?
        || Some(customer.as_str()) != text(s, "customer_gateway_id")?
        || !matches!(s.get("is_ipv6"),Some(Part::Bool(v)) if *v==ipv6)
    {
        return Err(ContractError::Scope);
    }
    for (field, v6) in [("bgp_config_ipv4", false), ("bgp_config_ipv6", true)] {
        let Some(config) = s.get(field) else { continue };
        if nested(Some(config), "routing_policy_id").is_none() {
            return Err(ContractError::Missing);
        }
        let a = nested_text(Some(config), "private_ip")?;
        let b = nested_text(Some(config), "peer_private_ip")?;
        match (a, b) {
            (Some(a), Some(b)) => bgp(a, b, v6)?,
            (None, None) => {}
            _ => return Err(ContractError::Combination),
        }
    }
    if matches!(s.get("enable_route_propagation"), Some(Part::Bool(true)))
        && r.policies == [None, None]
    {
        return Err(ContractError::Combination);
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, op: &str, r: &InterlinkReview<'_>) -> Result<()> {
    match op {
        "CreateVpnGateway" => gateway(s, r)?,
        "CreateCustomerGateway" | "UpdateCustomerGateway" => {
            if op == "CreateCustomerGateway"
                && s.get("ipv4_public").is_none()
                && s.get("ipv6_public").is_none()
            {
                return Err(ContractError::Missing);
            }
            for (field, v6) in [("ipv4_public", false), ("ipv6_public", true)] {
                if let Some(value) = text(s, field)? {
                    public(value, v6)?;
                }
            }
            if text(s, "ipv4_public")? != r.customer.0
                || text(s, "ipv6_public")? != r.customer.1
                || s.get("asn").map(Part::integer).transpose()? != r.customer.2.map(i128::from)
            {
                return Err(ContractError::Scope);
            }
        }
        "CreateConnection" | "UpdateConnection" => {
            if op == "CreateConnection" {
                connection(s, r)?;
            }
            if text(s, "initiation_policy")? == Some("unknown_initiation_policy") {
                return Err(ContractError::Value);
            }
            proposals(s.get("ikev2_ciphers"), true)?;
            proposals(s.get("esp_ciphers"), false)?;
            secret(s, op, r)?;
        }
        "ChangeConnectionPsk" => secret(s, op, r)?,
        "RenewConnectionPsk" => {
            let mode = match s.get("generate_revision") {
                Some(Part::Bool(v)) => Some(*v),
                _ => None,
            };
            if r.renew != Some(mode) {
                return Err(ContractError::Intent);
            }
        }
        "DeleteConnection" | "DeleteCustomerGateway" | "DeleteVpnGateway" | "UpdateVpnGateway" => {}
        _ => return Err(ContractError::Route),
    }
    Ok(())
}
