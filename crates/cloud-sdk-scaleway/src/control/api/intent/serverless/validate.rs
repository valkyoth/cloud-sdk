use super::*;

pub(super) fn scope(valid: bool) -> Result<()> {
    if valid {
        Ok(())
    } else {
        Err(ContractError::Scope)
    }
}

pub(super) fn confirm(valid: bool) -> Result<()> {
    if valid {
        Ok(())
    } else {
        Err(ContractError::Intent)
    }
}

pub(super) fn valid(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(ContractError::Value)
    }
}

pub(super) fn bound(actual: usize, max: usize) -> Result<()> {
    if actual <= max {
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

pub(super) fn name(value: &str) -> Result<()> {
    text(value, 63)?;
    valid(
        value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
            && !value.ends_with('-')
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-'),
    )
}

pub(super) fn host(value: &str) -> Result<()> {
    text(value, 253)?;
    EndpointIdentity::new(EndpointScheme::Https, value, 443, "/")
        .map_err(|_| ContractError::Value)?;
    let (_, suffix) = value.rsplit_once('.').ok_or(ContractError::Value)?;
    valid(
        suffix.len() >= 2
            && suffix.bytes().all(|b| b.is_ascii_lowercase())
            && !matches!(
                suffix,
                "local" | "localhost" | "internal" | "arpa" | "lan" | "onion"
            )
            && !value
                .split('.')
                .any(|v| v.starts_with("xn--") || v == "metadata"),
    )
}

pub(super) fn fields(s: Subject<'_>) -> Result<()> {
    for pair in s.fields {
        let field = pair.field.name;
        match &pair.part {
            Part::Null => return Err(ContractError::Value),
            Part::Text(v) if field == "access_key_id" => text(v, 128)?,
            Part::Text(v) if field == "id" || field.ends_with("_id") => id(v)?,
            Part::Text(v) if field == "name" => name(v)?,
            Part::Text(v) if field == "description" && !v.is_empty() => text(v, 4096)?,
            Part::Array(tags) if field == "tags" => {
                bound(tags.len(), 64)?;
                for (i, tag) in tags.iter().enumerate() {
                    let tag = tag.text()?;
                    text(tag, 128)?;
                    if tags.iter().take(i).any(|p| p.text() == Ok(tag)) {
                        return Err(ContractError::Duplicate);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn optional<'a>(s: Subject<'a>, field: &str) -> Result<Option<&'a str>> {
    s.get(field).map(Part::text).transpose()
}
pub(super) fn required<'a>(s: Subject<'a>, field: &str) -> Result<&'a str> {
    optional(s, field)?.ok_or(ContractError::Missing)
}
pub(super) fn target(s: Subject<'_>, field: &str, review: ResourceId<'_>) -> Result<()> {
    confirm(required(s, field)? == review.as_str())
}
pub(super) fn flag(s: Subject<'_>, field: &str) -> Result<Option<bool>> {
    match s.get(field) {
        None => Ok(None),
        Some(Part::Bool(value)) => Ok(Some(*value)),
        _ => Err(ContractError::Value),
    }
}
pub(super) fn number(s: Subject<'_>, field: &str) -> Result<Option<u32>> {
    s.get(field)
        .map(|v| u32::try_from(v.integer()?).map_err(|_| ContractError::Value))
        .transpose()
}
pub(super) fn object<'a>(s: Subject<'a>, part: &'a Part<'a>) -> Result<Subject<'a>> {
    let Part::Object(fields) = part else {
        return Err(ContractError::Value);
    };
    let inner = Subject { fields, ..s };
    self::fields(inner)?;
    Ok(inner)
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
pub(super) fn timeout(value: &str, max: i64) -> Result<Duration> {
    let ttl = Duration::parse(value)?;
    valid(ttl > Duration::new(0, 0)? && ttl <= Duration::new(max, 0)?)?;
    Ok(ttl)
}
pub(super) fn choice(s: Subject<'_>, keys: &[&str]) -> Result<()> {
    if keys.iter().filter(|k| s.get(k).is_some()).count() == 1 {
        Ok(())
    } else {
        Err(ContractError::Combination)
    }
}

pub(super) fn timezone(v: &str) -> Result<()> {
    text(v, 64)?;
    valid(
        v == "UTC"
            || v == "GMT"
            || v.contains('/')
                && v.split('/').all(|field| {
                    field
                        .as_bytes()
                        .first()
                        .is_some_and(u8::is_ascii_alphabetic)
                        && field
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-'))
                }),
    )
}
