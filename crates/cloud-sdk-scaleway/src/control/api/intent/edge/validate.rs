use super::*;
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};

pub(super) fn confirm(matches: bool) -> Result<()> {
    if matches {
        Ok(())
    } else {
        Err(ContractError::Intent)
    }
}

pub(super) fn exact(matches: bool) -> Result<()> {
    if matches {
        Ok(())
    } else {
        Err(ContractError::Scope)
    }
}

pub(super) fn label(value: &str, maximum: usize) -> Result<()> {
    if value.trim().is_empty() || value.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    if value.len() > maximum {
        return Err(ContractError::Limit);
    }
    Ok(())
}

pub(super) fn domain(value: &str) -> Result<()> {
    label(value, 253)?;
    EndpointIdentity::new(EndpointScheme::Https, value, 443, "/")
        .map_err(|_| ContractError::Value)?;
    let (_, suffix) = value.rsplit_once('.').ok_or(ContractError::Value)?;
    if suffix.len() < 2
        || !suffix.bytes().all(|b| b.is_ascii_lowercase())
        || matches!(
            suffix,
            "localhost"
                | "local"
                | "localdomain"
                | "internal"
                | "intranet"
                | "lan"
                | "arpa"
                | "onion"
        )
        || value
            .split('.')
            .any(|p| p.starts_with("xn--") || p == "metadata")
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn region(value: &str) -> Result<Region> {
    Region::parse(value).map_err(|_| ContractError::Value)
}

pub(super) fn id(value: &str) -> Result<()> {
    ResourceId::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

pub(super) fn plan_name(name: &str) -> Result<()> {
    if matches!(name, "starter" | "professional" | "advanced") {
        Ok(())
    } else {
        Err(ContractError::Value)
    }
}

pub(super) fn optional<'a>(s: Subject<'a>, name: &str) -> Result<Option<&'a str>> {
    s.get(name).map(Part::text).transpose()
}

pub(super) fn required<'a>(s: Subject<'a>, name: &str) -> Result<&'a str> {
    optional(s, name)?.ok_or(ContractError::Missing)
}

pub(super) fn target(s: Subject<'_>, name: &str, expected: ResourceId<'_>) -> Result<()> {
    confirm(required(s, name)? == expected.as_str())
}

pub(super) fn flag(s: Subject<'_>, name: &str) -> Result<Option<bool>> {
    match s.get(name) {
        None => Ok(None),
        Some(Part::Bool(value)) => Ok(Some(*value)),
        _ => Err(ContractError::Value),
    }
}

pub(super) fn items<'a>(s: Subject<'a>, name: &str) -> Result<&'a [Part<'a>]> {
    match s.get(name) {
        Some(Part::Array(values)) => Ok(values),
        None => Err(ContractError::Missing),
        _ => Err(ContractError::Value),
    }
}

pub(super) fn object<'a>(s: Subject<'a>, part: &'a Part<'a>) -> Result<Subject<'a>> {
    let Part::Object(fields) = part else {
        return Err(ContractError::Value);
    };
    let nested = Subject { fields, ..s };
    check_fields(nested)?;
    Ok(nested)
}

pub(super) fn nested<'a>(s: Subject<'a>, name: &str) -> Result<Subject<'a>> {
    object(s, s.get(name).ok_or(ContractError::Missing)?)
}

pub(super) fn check_fields(s: Subject<'_>) -> Result<()> {
    for pair in s.fields {
        match (pair.field.name, &pair.part) {
            (_, Part::Null) => return Err(ContractError::Value),
            ("name", Part::Text(value)) => label(value, 255)?,
            ("description", Part::Text(value)) if !value.is_empty() => label(value, 4096)?,
            (name, Part::Text(value)) if name == "id" || name.ends_with("_id") => id(value)?,
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn distinct(
    values: &[Part<'_>],
    bound: usize,
    check: fn(&str) -> Result<()>,
) -> Result<()> {
    if values.len() > bound {
        return Err(ContractError::Limit);
    }
    let mut seen = alloc::vec::Vec::new();
    seen.try_reserve_exact(values.len())
        .map_err(|_| ContractError::Allocation)?;
    for item in values {
        let value = item.text()?;
        check(value)?;
        seen.push(value);
    }
    seen.sort_unstable();
    if seen.windows(2).any(|p| p.first() == p.last()) {
        return Err(ContractError::Duplicate);
    }
    Ok(())
}
