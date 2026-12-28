use super::*;
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};

pub(super) fn region(s: Subject<'_>) -> Result<Region> {
    match s.destination.locality() {
        Locality::Regional(r @ (Region::FrPar | Region::NlAms | Region::PlWaw)) => Ok(r),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn context(s: Subject<'_>, item: &Value) -> Result<()> {
    check_account(s.account(), item)?;
    if let Some(value) = item.get("region")? {
        equal(value, region(s)?.as_str())?;
    }
    if let Some(value) = item.get("hosting_id")? {
        let Approval::Hosting(review) = s.intent.approval else {
            return Err(ContractError::Intent);
        };
        equal(value, review.id.ok_or(ContractError::Scope)?)?;
    }
    Ok(())
}

pub(super) fn confirm(ok: bool) -> Result<()> {
    if !ok {
        return Err(ContractError::Intent);
    }
    Ok(())
}

pub(super) fn required<'a>(s: Subject<'a>, key: &str) -> Result<&'a str> {
    s.get(key).ok_or(ContractError::Missing)?.text()
}

pub(super) fn object<'a>(s: Subject<'a>, value: &'a Part<'a>) -> Result<Subject<'a>> {
    let Part::Object(fields) = value else {
        return Err(ContractError::Value);
    };
    Ok(Subject { fields, ..s })
}

pub(super) fn flag(s: Subject<'_>, name: &str) -> Result<Option<bool>> {
    match s.get(name) {
        None => Ok(None),
        Some(Part::Bool(v)) => Ok(Some(*v)),
        _ => Err(ContractError::Value),
    }
}

pub(super) fn array<'a>(s: Subject<'a>, key: &str, max: usize) -> Result<Option<&'a [Part<'a>]>> {
    match s.get(key) {
        None => Ok(None),
        Some(Part::Array(items)) if items.len() <= max => Ok(Some(items)),
        Some(Part::Array(_)) => Err(ContractError::Limit),
        _ => Err(ContractError::Value),
    }
}

pub(super) fn selection(
    s: Subject<'_>,
    key: &str,
    expected: Option<&[&str]>,
    check: fn(&str) -> Result<()>,
) -> Result<()> {
    let Some(items) = array(s, key, 128)? else {
        return confirm(expected.is_none_or(|v| v.is_empty()));
    };
    if items.is_empty() && key != "tags" {
        return Err(ContractError::Missing);
    }
    if let Some(expected) = expected {
        confirm(items.len() == expected.len())?;
    }
    for (i, item) in items.iter().enumerate() {
        let text = item.text()?;
        check(text)?;
        if let Some(expected) = expected {
            confirm(expected.get(i) == Some(&text))?;
        }
        if items.iter().take(i).any(|p| p.text() == Ok(text)) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

pub(super) fn expect(value: Presence<Observed<'_>>, target: &str) -> Result<()> {
    if !value.required()?.inspect(|s| s == target)? {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn unique(items: &[Value], key: &str, max: usize) -> Result<()> {
    if items.len() > max {
        return Err(ContractError::Limit);
    }
    for (i, item) in items.iter().enumerate() {
        item.required(key)?.with_text(|v| {
            label(v, 255)?;
            for other in items.iter().take(i) {
                if other.required(key)?.with_text(|s| s == v)? {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        })??;
    }
    Ok(())
}

pub(super) fn label(value: &str, limit: usize) -> Result<()> {
    if value.len() > limit {
        return Err(ContractError::Limit);
    }
    if value.trim().is_empty() || value.trim() != value || value.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn tag(value: &str) -> Result<()> {
    label(value, 128)
}

pub(super) fn uuid(id: &str) -> Result<()> {
    ResourceId::new(id)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

pub(super) fn identifier(name: &str) -> Result<()> {
    label(name, 128)?;
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        || name.starts_with('.')
        || name.contains("..")
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn slug(value: &str) -> Result<()> {
    label(value, 63)?;
    if value.starts_with('-')
        || value.ends_with('-')
        || !value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn domain(value: &str) -> Result<()> {
    label(value, 253)?;
    EndpointIdentity::new(EndpointScheme::Https, value, 443, "/")
        .map_err(|_| ContractError::Value)?;
    if !value
        .rsplit_once('.')
        .is_some_and(|(_, last)| last.bytes().all(|b| b.is_ascii_lowercase()))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn email(value: &str) -> Result<()> {
    label(value, 254)?;
    let (local, host) = value.split_once('@').ok_or(ContractError::Value)?;
    if local.is_empty()
        || local.len() > 64
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^_`{|}~".contains(&b))
    {
        return Err(ContractError::Value);
    }
    domain(host)
}

pub(super) fn panel_name(name: &str) -> Result<()> {
    if !matches!(name, "cpanel" | "plesk" | "wordpress") {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn times(item: &Value, from: &str, to: &str) -> Result<()> {
    let stamp = |key| -> Result<Option<Timestamp>> {
        let Some(v) = item.get(key)?.filter(|v| v.kind() != Json::Null) else {
            return Ok(None);
        };
        Ok(Some(v.with_text(Timestamp::parse)??))
    };
    if let (Some(a), Some(b)) = (stamp(from)?, stamp(to)?)
        && a > b
    {
        return Err(ContractError::Value);
    }
    Ok(())
}
