use super::*;
use alloc::vec::Vec;
use core::net::IpAddr;

pub(super) fn split(value: &str, ipv6: bool) -> Result<(IpAddr, u32)> {
    let (address, prefix) = value.split_once('/').ok_or(ContractError::Value)?;
    let address = ip(address, ipv6)?;
    let bits = if ipv6 { 128 } else { 32 };
    let prefix = crate::wire::scalar::parse_u32(prefix)?;
    if prefix > bits {
        return Err(ContractError::Value);
    }
    Ok((address, prefix))
}

pub(super) fn ip(value: &str, ipv6: bool) -> Result<IpAddr> {
    let address = value.parse::<IpAddr>().map_err(|_| ContractError::Value)?;
    if address.is_ipv6() != ipv6 || matches!(address, IpAddr::V6(v) if v.to_ipv4_mapped().is_some())
    {
        return Err(ContractError::Value);
    }
    Ok(address)
}

type Network = (IpAddr, u32);

fn network(value: &str, ipv6: bool) -> Result<Network> {
    let (ip, prefix) = split(value, ipv6)?;
    let (bits, n) = match ip {
        IpAddr::V4(v) => (32u32, u128::from(u32::from(v))),
        IpAddr::V6(v) => (128u32, u128::from(v)),
    };
    if n.trailing_zeros() < bits.saturating_sub(prefix) {
        return Err(ContractError::Value);
    }
    Ok((ip, prefix))
}

fn filters(
    values: Option<&Part<'_>>,
    approved: Option<&[&str]>,
    ipv6: bool,
    allow_default: bool,
) -> Result<()> {
    let (Some(Part::Array(items)), Some(expected)) = (values, approved) else {
        return if values.is_none() && approved.is_none() {
            Ok(())
        } else {
            Err(ContractError::Intent)
        };
    };
    if items.len() != expected.len() {
        return Err(ContractError::Scope);
    }
    // Count fractions of the address space in 128-bit units. Overlap
    // can only make this conservative, never hide a split default route.
    let mut total = 0u128;
    let mut seen = Vec::new();
    seen.try_reserve_exact(items.len())
        .map_err(|_| ContractError::Allocation)?;
    for (p, approved) in items.iter().zip(expected) {
        if p.text()? != *approved {
            return Err(ContractError::Scope);
        }
        let net = network(approved, ipv6)?;
        if seen.contains(&net) {
            return Err(ContractError::Duplicate);
        }
        seen.push(net);
        if !allow_default {
            total = 1u128
                .checked_shl(128u32.saturating_sub(net.1))
                .and_then(|n| total.checked_add(n))
                .ok_or(ContractError::Intent)?;
        }
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, review: &InterlinkReview<'_>) -> Result<()> {
    let incoming = s.get("prefix_filter_in");
    let outgoing = s.get("prefix_filter_out");
    if s.get("is_ipv6").is_none() && incoming.is_none() && outgoing.is_none() {
        return Ok(());
    }
    let (ipv6, accept, advertise) = review.filters.ok_or(ContractError::Intent)?;
    if let Some(Part::Bool(requested)) = s.get("is_ipv6")
        && *requested != ipv6
    {
        return Err(ContractError::Scope);
    }
    filters(incoming, accept, ipv6, review.default_routes)?;
    filters(outgoing, advertise, ipv6, review.default_routes)
}

pub(super) fn response(s: Subject<'_>, item: &Value) -> Result<()> {
    let ipv6 = item.required("is_ipv6")?.boolean()?;
    if s.get("prefix_filter_in").is_some() || s.get("prefix_filter_out").is_some() {
        let Approval::Interlink(review) = s.intent.approval else {
            return Err(ContractError::Intent);
        };
        if !matches!(review.filters, Some((approved, _, _)) if approved == ipv6) {
            return Err(ContractError::Scope);
        }
    }
    selected(s, "ipv6", item, "is_ipv6")?;
    selected(s, "is_ipv6", item, "is_ipv6")?;
    for key in ["prefix_filter_in", "prefix_filter_out"] {
        let values = item.required(key)?.array()?;
        if values.len() > 256 {
            return Err(ContractError::Limit);
        }
        let mut seen = Vec::new();
        seen.try_reserve_exact(values.len())
            .map_err(|_| ContractError::Allocation)?;
        for v in values {
            let net = v.with_text(|v| network(v, ipv6))??;
            if seen.contains(&net) {
                return Err(ContractError::Duplicate);
            }
            seen.push(net);
        }
        if let Some(Part::Array(items)) = s.get(key) {
            if seen.len() != items.len() {
                return Err(ContractError::Scope);
            }
            for p in items {
                if !seen.contains(&network(p.text()?, ipv6)?) {
                    return Err(ContractError::Scope);
                }
            }
        } else if s.get("is_ipv6").is_some() && !seen.is_empty() {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}
