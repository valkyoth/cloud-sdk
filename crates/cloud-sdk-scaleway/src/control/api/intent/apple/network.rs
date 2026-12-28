//! Private Network routes also admit fr-par-1. Do not silently substitute
//! a server read from fr-par-3 when reviewing that zone's associations.
use super::*;

const LIMIT: usize = 8;

pub(super) fn request(s: Subject<'_>, action: &str, review: &AppleReview<'_>) -> Result<()> {
    let current = review.networks.ok_or(ContractError::Intent)?;
    if current.len() > LIMIT {
        return Err(ContractError::Limit);
    }
    for (n, item) in current.iter().enumerate() {
        id(item)?;
        if current.iter().take(n).any(|p| p == item) {
            return Err(ContractError::Duplicate);
        }
    }
    match action {
        "DeleteServerPrivateNetwork" => {
            if !current.contains(&text(s, "private_network_id")?) {
                return Err(ContractError::Intent);
            }
        }
        "AddServerPrivateNetwork" => {
            let network = text(s, "private_network_id")?;
            if current.contains(&network) {
                return Err(ContractError::Duplicate);
            }
            if current.len() == LIMIT {
                return Err(ContractError::Limit);
            }
            if review.addresses.len() != 1 {
                return Err(ContractError::Intent);
            }
            requested(review, network, addresses(s.get("ipam_ip_ids"))?)?;
        }
        "SetServerPrivateNetworks" => {
            review.require(Effect::ReplaceNetworks)?;
            let entries = mapping(s)?;
            if entries.len() > LIMIT {
                return Err(ContractError::Limit);
            }
            if entries.len() != review.addresses.len() {
                return Err(ContractError::Intent);
            }
            for (i, (network, part)) in entries.iter().enumerate() {
                id(network)?;
                let ips = addresses(Some(part))?;
                requested(review, network, ips)?;
                for (_, earlier) in entries.iter().take(i) {
                    let others = addresses(Some(earlier))?;
                    if ips
                        .iter()
                        .any(|ip| others.iter().any(|other| ip.text() == other.text()))
                    {
                        return Err(ContractError::Duplicate);
                    }
                }
            }
        }
        _ => return Err(ContractError::Route),
    }
    Ok(())
}

fn mapping(s: Subject<'_>) -> Result<&[(&str, Part<'_>)]> {
    match s.get("per_private_network_ipam_ip_ids") {
        Some(Part::Map(links)) => Ok(links),
        _ => Err(ContractError::Missing),
    }
}

fn addresses<'a>(part: Option<&'a Part<'a>>) -> Result<&'a [Part<'a>]> {
    match part {
        None => Ok(&[]),
        Some(Part::Array(ips)) => Ok(ips),
        // Only [] is documented as requesting allocation. Never infer this from null.
        _ => Err(ContractError::Value),
    }
}

fn requested(review: &AppleReview<'_>, network: &str, ips: &[Part<'_>]) -> Result<()> {
    validate_ids(ips)?;
    if ips.is_empty() {
        review.require(Effect::AutomaticAddress)?;
    }
    let (_, expected) = review
        .addresses
        .iter()
        .find(|(target, _)| *target == network)
        .ok_or(ContractError::Intent)?;
    if ips.len() != expected.len()
        || !ips
            .iter()
            .all(|ip| ip.text().is_ok_and(|v| expected.contains(&v)))
    {
        return Err(ContractError::Intent);
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, action: &str, data: &Value) -> Result<()> {
    match action {
        "GetServerPrivateNetwork" | "AddServerPrivateNetwork" => association(s, action, data),
        "ListServerPrivateNetworks" | "SetServerPrivateNetworks" => {
            let entries = data.required("server_private_networks")?.array()?;
            unique(entries, Some("id"), 100)?;
            if action == "SetServerPrivateNetworks" && entries.len() != mapping(s)?.len() {
                return Err(ContractError::Combination);
            }
            if s.get("server_id").is_some()
                && (entries.len() > LIMIT
                    || data
                        .get("total_count")?
                        .map(validation::unsigned)
                        .transpose()?
                        .is_some_and(|n| n > 8))
            {
                return Err(ContractError::Limit);
            }
            for (i, item) in entries.iter().enumerate() {
                association(s, action, item)?;
                let mut count = 1usize;
                for earlier in entries.iter().take(i) {
                    if identical(item, earlier, "server_id")? {
                        count = count.checked_add(1).ok_or(ContractError::Limit)?;
                        if count > LIMIT {
                            return Err(ContractError::Limit);
                        }
                        if identical(item, earlier, "private_network_id")?
                            || vlan(item)?.is_some() && vlan(item)? == vlan(earlier)?
                            || reused_address(item, earlier)?
                        {
                            return Err(ContractError::Duplicate);
                        }
                    }
                }
            }
            Ok(())
        }
        _ => Err(ContractError::Route),
    }
}

fn identical(a: &Value, b: &Value, field: &str) -> Result<bool> {
    let second = b.required(field)?;
    a.required(field)?
        .with_text(|x| Ok(second.with_text(|y| x == y)?))?
}

fn vlan(v: &Value) -> Result<Option<u64>> {
    optional(v, "vlan")?.map(validation::unsigned).transpose()
}

fn assigned(v: &Value) -> Result<&[Value]> {
    Ok(v.get("ipam_ip_ids")?
        .map(Value::array)
        .transpose()?
        .unwrap_or_default())
}

// Both lists have already been checked and bounded by association().
fn reused_address(a: &Value, b: &Value) -> Result<bool> {
    let existing = assigned(b)?;
    for item in assigned(a)? {
        if item.with_text(|id| existing.iter().any(|other| equal(other, id).is_ok()))? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn association(s: Subject<'_>, action: &str, v: &Value) -> Result<()> {
    check_account(s.account(), v)?;
    v.required("id")?.with_text(id)??;
    if let Some(expected) = s.account().project() {
        equal(v.required("project_id")?, expected.as_str())?;
    } else {
        v.required("project_id")?.with_text(id)??;
    }
    for field in ["server_id", "private_network_id"] {
        let value = v.required(field)?;
        value.with_text(id)??;
        if let Some(expected) = s.get(field) {
            echo(value, expected)?;
        }
    }
    chronology(v)?;
    let attached = v
        .required("status")?
        .with_text(|status| status == "attached")?;
    let tag = vlan(v)?;
    if tag.is_some_and(|n| !(1..=4094).contains(&n)) || attached && tag.is_none() {
        return Err(ContractError::Value);
    }
    let ips = assigned(v)?;
    unique(ips, None, 128)?;
    for item in ips {
        item.with_text(id)??;
    }
    let expected = match action {
        "SetServerPrivateNetworks" => {
            let mappings = mapping(s)?;
            let (_, value) = v
                .required("private_network_id")?
                .with_text(|id| mappings.iter().find(|(network, _)| *network == id))?
                .ok_or(ContractError::Scope)?;
            addresses(Some(value))?
        }
        "AddServerPrivateNetwork" => addresses(s.get("ipam_ip_ids"))?,
        _ => {
            if let Some(Part::Array(query)) = s.query("ipam_ip_ids")
                && !ips
                    .iter()
                    .any(|ip| query.iter().any(|q| echo(ip, q).is_ok()))
            {
                return Err(ContractError::Scope);
            }
            return Ok(());
        }
    };
    if expected.is_empty() {
        // Only Set documents the next available IP for an empty list.
        if action == "SetServerPrivateNetworks" && attached && ips.is_empty() {
            return Err(ContractError::Missing);
        }
    } else if expected.len() != ips.len()
        || !ips
            .iter()
            .all(|ip| expected.iter().any(|p| echo(ip, p).is_ok()))
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}
