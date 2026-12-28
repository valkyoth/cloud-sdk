use super::*;

pub(super) fn valid(value: bool) -> Result<()> {
    if value {
        Ok(())
    } else {
        Err(ContractError::Value)
    }
}
pub(super) fn scope(value: bool) -> Result<()> {
    if value {
        Ok(())
    } else {
        Err(ContractError::Scope)
    }
}
pub(super) fn confirm(value: bool) -> Result<()> {
    if value {
        Ok(())
    } else {
        Err(ContractError::Intent)
    }
}
pub(super) fn bound(size: usize, max: usize) -> Result<()> {
    if size <= max {
        Ok(())
    } else {
        Err(ContractError::Limit)
    }
}
pub(super) fn locality(s: Subject<'_>) -> Result<Region> {
    match s.destination.locality() {
        Locality::Regional(region) => Ok(region),
        _ => Err(ContractError::Route),
    }
}
pub(super) fn id(value: &str) -> Result<()> {
    ResourceId::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}
pub(super) fn text(value: &str, max: usize) -> Result<()> {
    bound(value.len(), max)?;
    valid(!value.trim().is_empty() && !value.contains(char::is_control))
}
pub(super) fn document(value: &str, max: usize) -> Result<()> {
    bound(value.len(), max)?;
    valid(
        !value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')),
    )
}
pub(super) fn label(value: &str) -> Result<()> {
    text(value, 128)?;
    valid(
        value.trim() == value
            && value
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || matches!(v, b'-' | b'_' | b'.' | b' ')),
    )
}
pub(super) fn optional<'a>(s: Subject<'a>, key: &str) -> Result<Option<&'a str>> {
    s.get(key).map(Part::text).transpose()
}
pub(super) fn required<'a>(s: Subject<'a>, key: &str) -> Result<&'a str> {
    optional(s, key)?.ok_or(ContractError::Missing)
}
pub(super) fn target(s: Subject<'_>, key: &str, expected: ResourceId<'_>) -> Result<()> {
    confirm(required(s, key)? == expected.as_str())
}
pub(super) fn flag(s: Subject<'_>, key: &str) -> Result<Option<bool>> {
    match s.get(key) {
        None => Ok(None),
        Some(Part::Bool(v)) => Ok(Some(*v)),
        _ => Err(ContractError::Value),
    }
}
pub(super) fn number(s: Subject<'_>, key: &str) -> Result<Option<u32>> {
    s.get(key)
        .map(|v| u32::try_from(v.integer()?).map_err(|_| ContractError::Value))
        .transpose()
}
pub(super) fn object<'a>(s: Subject<'a>, part: &'a Part<'a>) -> Result<Subject<'a>> {
    let Part::Object(items) = part else {
        return Err(ContractError::Value);
    };
    let nested = Subject { fields: items, ..s };
    fields(nested)?;
    Ok(nested)
}
pub(super) fn nested<'a>(s: Subject<'a>, key: &str) -> Result<Subject<'a>> {
    object(s, s.get(key).ok_or(ContractError::Missing)?)
}
pub(super) fn array<'a>(s: Subject<'a>, key: &str) -> Result<&'a [Part<'a>]> {
    match s.get(key) {
        Some(Part::Array(items)) => Ok(items),
        None => Err(ContractError::Missing),
        _ => Err(ContractError::Value),
    }
}
pub(super) fn fields(s: Subject<'_>) -> Result<()> {
    for pair in s.fields {
        let field = pair.field.name;
        match &pair.part {
            Part::Null => return Err(ContractError::Value),
            Part::Text(value) if field.ends_with("_id") => id(value)?,
            Part::Text(value) if field == "name" || field == "workflow_definition_name" => {
                label(value)?
            }
            Part::Text(value) if field == "description" => document(value, 4096)?,
            Part::Array(entries)
                if matches!(field, "tags" | "statuses" | "trigger_types" | "targets") =>
            {
                bound(entries.len(), if field == "tags" { 64 } else { 16 })?;
                for (i, item) in entries.iter().enumerate() {
                    let value = item.text()?;
                    text(value, 128)?;
                    valid(field == "tags" || !value.starts_with("unknown_"))?;
                    if entries.iter().take(i).any(|p| p.text() == Ok(value)) {
                        return Err(ContractError::Duplicate);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}
