//! Reject ambiguous spellings rather than rewriting the approved target.
//! Callers supply independently converted lower-case IDNA ASCII labels.
use super::*;
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};

fn labels(text: &str, record: bool) -> Result<()> {
    nonempty(text.len(), 253)?;
    for (i, label) in text.split('.').enumerate() {
        if record && i == 0 && label == "*" {
            continue;
        }
        if !(1..=63).contains(&label.len())
            || label.starts_with('-')
            || label.ends_with('-')
            || !label.bytes().all(|c| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || record && c == b'_'
            })
        {
            return Err(ContractError::Value);
        }
    }
    Ok(())
}

pub(super) fn domain(text: &str) -> Result<()> {
    labels(text, false)?;
    if !text.contains('.')
        || text
            .rsplit('.')
            .next()
            .is_none_or(|t| !t.bytes().any(|b| b.is_ascii_lowercase()))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn search(text: &str) -> Result<()> {
    if text.contains('.') {
        domain(text)
    } else {
        labels(text, false)
    }
}

pub(super) fn tld(text: &str) -> Result<()> {
    labels(text, false)?;
    if !text.bytes().any(|c| c.is_ascii_lowercase()) {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn child(name: &str, parent: &str) -> bool {
    name.strip_suffix(parent)
        .is_some_and(|p| p.ends_with('.') && p.len() > 1)
}

pub(super) fn fqdn(text: &str) -> Result<()> {
    domain(text.strip_suffix('.').unwrap_or(text))
}

pub(super) fn certificate(text: &str) -> Result<()> {
    limit(text.len(), 253)?;
    domain(text.strip_prefix("*.").unwrap_or(text))
}

pub(super) fn zone(domain_name: &str, sub: &str) -> Result<()> {
    domain(domain_name)?;
    if !sub.is_empty() {
        labels(sub, false)?;
        limit(
            sub.len()
                .saturating_add(domain_name.len())
                .saturating_add(1),
            253,
        )?;
    }
    Ok(())
}

pub(super) fn relative(text: &str, zone: &str) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    labels(text, true)?;
    if text == zone || child(text, zone) {
        return Err(ContractError::Scope);
    }
    limit(text.len().saturating_add(zone.len()).saturating_add(1), 253)
}

pub(super) fn ipv4(text: &str) -> Result<()> {
    text.parse::<Ipv4Addr>()
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

pub(super) fn ipv6(text: &str) -> Result<()> {
    text.parse::<Ipv6Addr>()
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

pub(super) fn glue(text: &str) -> Result<()> {
    let ip = text
        .parse::<IpAddr>()
        .map_err(|_| ContractError::Value)?
        .to_canonical();
    if ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        || matches!(ip,IpAddr::V4(v) if v.is_broadcast() || v.is_link_local())
        || matches!(ip,IpAddr::V6(v) if v.is_unicast_link_local())
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn ips(items: &[Part<'_>]) -> Result<()> {
    nonempty(items.len(), 32)?;
    for (i, item) in items.iter().enumerate() {
        let text = item.text()?;
        glue(text)?;
        let ip = text
            .parse::<IpAddr>()
            .map_err(|_| ContractError::Value)?
            .to_canonical();
        for old in prior(items, i)? {
            if old
                .text()?
                .parse::<IpAddr>()
                .map_err(|_| ContractError::Value)?
                .to_canonical()
                == ip
            {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn observed_ips(items: &[Value], expected: Option<&[Part<'_>]>) -> Result<()> {
    limit(items.len(), 32)?;
    if expected.is_some_and(|v| v.len() != items.len()) {
        return Err(ContractError::Scope);
    }
    for (i, item) in items.iter().enumerate() {
        checked(item, glue)?;
        let ip = item
            .with_text(str::parse::<IpAddr>)?
            .map_err(|_| ContractError::Value)?
            .to_canonical();
        for old in prior(items, i)? {
            if old
                .with_text(str::parse::<IpAddr>)?
                .map_err(|_| ContractError::Value)?
                .to_canonical()
                == ip
            {
                return Err(ContractError::Duplicate);
            }
        }
        if let Some(expected) = expected
            && !expected.iter().any(|e| {
                e.text()
                    .ok()
                    .and_then(|v| v.parse::<IpAddr>().ok())
                    .is_some_and(|v| v.to_canonical() == ip)
            })
        {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

pub(super) fn subnet(value: &str) -> Result<()> {
    let (ip, bits) = value.split_once('/').ok_or(ContractError::Value)?;
    let bits = crate::wire::scalar::parse_u32(bits)?;
    let valid = match ip.parse::<IpAddr>().map_err(|_| ContractError::Value)? {
        IpAddr::V4(addr) => {
            bits <= 32 && u32::from(addr).trailing_zeros() >= 32_u32.saturating_sub(bits)
        }
        IpAddr::V6(addr) => {
            bits <= 128 && u128::from(addr).trailing_zeros() >= 128_u32.saturating_sub(bits)
        }
    };
    if !valid {
        return Err(ContractError::Value);
    }
    Ok(())
}
