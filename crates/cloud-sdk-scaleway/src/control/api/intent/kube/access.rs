use super::*;
use core::net::Ipv6Addr;

/// Exact allowlist entries independently approved for an ACL add or set.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KubeAcl<'a> {
    /// Canonical, network-aligned IP prefix, including its length.
    Subnet(&'a str),
    /// The provider's entire address set. Requires separate broad approval.
    ScalewayRanges,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Range {
    V4(u32, u32),
    V6(u128, u32),
    Scaleway,
}

fn subnet(value: &str) -> Result<Range> {
    if !value.contains(':') {
        let (start, end) = cluster::cidr(value, 32)?;
        return Ok(Range::V4(start, end));
    }
    let (base, bits) = value.split_once('/').ok_or(ContractError::Value)?;
    let address = base.parse::<Ipv6Addr>().map_err(|_| ContractError::Value)?;
    if address.to_ipv4_mapped().is_some()
        || !bits.bytes().all(|b| b.is_ascii_digit())
        || bits.len() > 1 && bits.starts_with('0')
    {
        return Err(ContractError::Value);
    }
    let n = bits.parse::<u32>().map_err(|_| ContractError::Value)?;
    let start = u128::from(address);
    if n > 128 || start.trailing_zeros() < 128u32.saturating_sub(n) {
        return Err(ContractError::Value);
    }
    Ok(Range::V6(start, n))
}

fn entry(s: Subject<'_>) -> Result<KubeAcl<'_>> {
    match (text(s, "ip")?, s.get("scaleway_ranges")) {
        (Some(cidr), None) => Ok(KubeAcl::Subnet(cidr)),
        (None, Some(Part::Bool(true))) => Ok(KubeAcl::ScalewayRanges),
        _ => Err(ContractError::Combination),
    }
}

fn range(entry: KubeAcl<'_>) -> Result<Range> {
    match entry {
        KubeAcl::Subnet(cidr) => subnet(cidr),
        KubeAcl::ScalewayRanges => Ok(Range::Scaleway),
    }
}

pub(super) fn request(s: Subject<'_>, op: &str, r: &KubeReview<'_>) -> Result<()> {
    let Some(Part::Array(items)) = s.get("acls") else {
        return Err(ContractError::Missing);
    };
    let approved = r.rules.ok_or(ContractError::Intent)?;
    if items.len() != approved.len() {
        return Err(ContractError::Scope);
    }
    if items.is_empty() {
        if op == "AddClusterACLRules" {
            return Err(ContractError::Missing);
        }
        if !r.broad {
            return Err(ContractError::Intent);
        }
    }
    let mut seen = alloc::vec::Vec::new();
    seen.try_reserve_exact(items.len())
        .map_err(|_| ContractError::Allocation)?;
    // Sum conservatively to catch split defaults even if prefixes overlap.
    let mut v4 = 0u64;
    let mut v6 = 0u128;
    for (p, approval) in items.iter().zip(approved) {
        let address = entry(object(s, p)?)?;
        if address != *approval {
            return Err(ContractError::Scope);
        }
        let current = range(address)?;
        if seen.contains(&current) {
            return Err(ContractError::Duplicate);
        }
        seen.push(current);
        if r.broad {
            continue;
        }
        match current {
            Range::Scaleway => return Err(ContractError::Intent),
            Range::V4(first, last) => {
                v4 = v4.saturating_add(u64::from(last.saturating_sub(first)).saturating_add(1));
                if v4 > u64::from(u32::MAX) {
                    return Err(ContractError::Intent);
                }
            }
            Range::V6(_, bits) => {
                v6 = 1u128
                    .checked_shl(128u32.saturating_sub(bits))
                    .and_then(|n| v6.checked_add(n))
                    .ok_or(ContractError::Intent)?;
            }
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, data: &Value) -> Result<()> {
    let list = data.required("rules")?.array()?;
    if list.len() > 256 {
        return Err(ContractError::Limit);
    }
    let mut seen = alloc::vec::Vec::new();
    seen.try_reserve_exact(list.len())
        .map_err(|_| ContractError::Allocation)?;
    for (i, item) in list.iter().enumerate() {
        result::resource(s, item, "acl-rules", "id", None)?;
        result::unique(list, i, item, "id")?;
        let actual = match (optional(item, "ip")?, optional(item, "scaleway_ranges")?) {
            (Some(value), None) => value.with_text(subnet)??,
            (None, Some(flag)) if flag.boolean()? => Range::Scaleway,
            _ => return Err(ContractError::Combination),
        };
        if seen.contains(&actual) {
            return Err(ContractError::Duplicate);
        }
        seen.push(actual);
    }
    if let Some(Part::Array(items)) = s.get("acls") {
        if seen.len() != items.len() {
            return Err(ContractError::Scope);
        }
        for p in items {
            let rule = object(s, p)?;
            let wanted = range(entry(rule)?)?;
            let pos = seen
                .iter()
                .position(|v| *v == wanted)
                .ok_or(ContractError::Scope)?;
            selected(
                rule,
                "description",
                list.get(pos).ok_or(ContractError::Missing)?,
                "description",
            )?;
        }
    }
    Ok(())
}
