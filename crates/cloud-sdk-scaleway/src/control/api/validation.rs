use super::schema::Kind;
use super::*;
use crate::identity::{ResourceId, Srn};
use crate::wire::{json::Kind as Json, scalar};

mod catalog;
mod request;
mod response;

pub(super) use catalog::lab_reference;
pub(super) use request::check as request;
pub(super) use response::check as response;

pub(super) fn unsigned(value: &Value) -> Result<u64> {
    match value.kind() {
        Json::Text => Ok(value.with_text(scalar::parse_u64)??),
        Json::Number => Ok(value.unsigned()?),
        _ => Err(ContractError::Value),
    }
}

pub(super) fn signed(value: &Value) -> Result<i64> {
    match value.kind() {
        Json::Text => Ok(value.with_text(scalar::parse_i64)??),
        Json::Number => Ok(value.signed()?),
        _ => Err(ContractError::Value),
    }
}

fn range(rule: &Rule, n: i128) -> Result<()> {
    if rule.lower.is_some_and(|min| n < min) || rule.upper.is_some_and(|max| n > max) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn count(rule: &Rule, n: usize) -> Result<()> {
    range(rule, i128::try_from(n).map_err(|_| ContractError::Limit)?)
}

fn valid_network(text: &str) -> bool {
    let Some((addr, prefix)) = text.split_once('/') else {
        return false;
    };
    let Ok(ip) = addr.parse::<core::net::IpAddr>() else {
        return false;
    };
    scalar::parse_u32(prefix).is_ok_and(|n| n <= if ip.is_ipv4() { 32 } else { 128 })
}

pub(super) fn text(rule: &Rule, text: &str, outbound: bool) -> Result<()> {
    if !matches!(rule.kind, Kind::Base64) && text.len() > 1_048_576 {
        return Err(ContractError::Limit);
    }
    count(rule, text.chars().count())?;
    if outbound && !rule.choices.is_empty() && !rule.choices.contains(&text) {
        return Err(ContractError::Value);
    }
    if let Some(table) = rule.pattern
        && matches_pattern(table, text.as_bytes()) != Some(true)
    {
        return Err(ContractError::Value);
    }
    let valid = match rule.kind {
        Kind::String => true,
        Kind::Timestamp => scalar::Timestamp::parse(text).is_ok(),
        Kind::Duration => scalar::Duration::parse(text).is_ok(),
        Kind::Base64 => base64_ng::ct::STANDARD.validate(text.as_bytes()),
        Kind::Uuid => ResourceId::new(text).is_ok(),
        Kind::UuidOrDetach => text.is_empty() || ResourceId::new(text).is_ok(),
        Kind::Srn => Srn::parse(text).is_ok(),
        Kind::Ip => text.parse::<core::net::IpAddr>().is_ok(),
        Kind::Cidr => valid_network(text),
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err(ContractError::Value)
    }
}

// Each generated DFA starts with a byte-to-class table followed by rows
// of little-endian u16: accepting flag followed by one transition per class.
fn matches_pattern(table: &[u8], text: &[u8]) -> Option<bool> {
    let (classes, states) = table.split_at_checked(256)?;
    let stride = usize::from(*classes.last()?)
        .checked_add(2)?
        .checked_mul(2)?;
    let mut row = 0usize;
    for byte in text {
        let class = usize::from(*classes.get(usize::from(*byte))?);
        let offset = row.checked_add(class.checked_add(1)?.checked_mul(2)?)?;
        let (next, _) = states.get(offset..)?.split_first_chunk::<2>()?;
        row = usize::from(u16::from_le_bytes(*next)).checked_mul(stride)?;
    }
    let (accept, _) = states.get(row..)?.split_first_chunk::<2>()?;
    Some(u16::from_le_bytes(*accept) == 1)
}

fn groups(definition: &Definition, exists: impl Fn(&str) -> bool) -> Result<()> {
    let present = |set: &[&str]| set.iter().filter(|name| exists(name)).count();
    if definition.exactly_one.iter().any(|set| present(set) != 1)
        || definition.at_most_one.iter().any(|set| present(set) > 1)
    {
        return Err(ContractError::Combination);
    }
    Ok(())
}
