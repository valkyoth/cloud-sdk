use super::*;

/// A Kafka cluster supports only private networks, despite the separate
/// public endpoint shape in the API definitions.
pub(super) fn spec(s: Subject<'_>, value: &Part<'_>, expected: ResourceId<'_>) -> Result<()> {
    let details = object(s, value)?;
    if details.get("public_network").is_some() {
        return Err(ContractError::Combination);
    }
    let item = object(
        details,
        details
            .get("private_network")
            .ok_or(ContractError::Missing)?,
    )?;
    let actual = required(item, "private_network_id")?;
    id(actual)?;
    bind(item, "private_network_id", expected.as_str())
}

pub(super) fn plan(s: Subject<'_>, plan: &KafkaPlan<'_>, create: bool) -> Result<()> {
    let approved = plan.networks;
    if approved.is_empty() || approved.len() > 32 {
        return Err(ContractError::Limit);
    }
    for (i, key) in approved.iter().enumerate() {
        if approved.iter().take(i).any(|p| p == key) {
            return Err(ContractError::Duplicate);
        }
    }
    if create {
        let Some(Part::Array(items)) = s.get("endpoints") else {
            return Err(ContractError::Missing);
        };
        if approved.len() != items.len() {
            return Err(ContractError::Scope);
        }
        for (requested, expected) in items.iter().zip(approved) {
            spec(s, requested, *expected)?;
        }
    }
    Ok(())
}

pub(super) fn dns(name: &str) -> Result<()> {
    if name.len() > 253
        || name.split('.').any(|p| {
            p.is_empty()
                || p.len() > 63
                || p.starts_with('-')
                || p.ends_with('-')
                || !p
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

// This is a grammar and region check, not authority to connect to a broker.
fn broker(value: &str, location: Region) -> Result<()> {
    dns(value)?;
    let (host, suffix) = value.rsplit_once(".kafka.").ok_or(ContractError::Scope)?;
    if host.is_empty() || suffix.strip_suffix(".scw.cloud") != Some(location.as_str()) {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn endpoint(
    s: Subject<'_>,
    item: &Value,
    allowed: &[ResourceId<'_>],
    pending: bool,
) -> Result<()> {
    kafka_identity(s, item, "endpoints", "id", None)?;
    if optional(item, "public_network")?.is_some() {
        return Err(ContractError::Combination);
    }
    let private = item.required("private_network")?;
    let actual = private.required("private_network_id")?;
    actual.with_text(id)??;
    if !allowed.is_empty()
        && !allowed
            .iter()
            .any(|key| equal(actual, key.as_str()).is_ok())
    {
        return Err(ContractError::Scope);
    }
    let port = item.required("port")?.unsigned()?;
    if !(1..=65535).contains(&port) {
        return Err(ContractError::Value);
    }
    let names = item.required("dns_records")?.array()?;
    if names.len() > 64 {
        return Err(ContractError::Limit);
    }
    if !pending && names.is_empty() {
        return Err(ContractError::Missing);
    }
    for (i, name) in names.iter().enumerate() {
        name.with_text(|v| {
            broker(v, region(s)?)?;
            if names.iter().take(i).any(|p| equal(p, v).is_ok()) {
                return Err(ContractError::Duplicate);
            }
            Ok(())
        })??;
    }
    Ok(())
}

pub(super) fn endpoints(
    s: Subject<'_>,
    item: &Value,
    plan: Option<&KafkaPlan<'_>>,
    pending: bool,
) -> Result<()> {
    let list = item.required("endpoints")?.array()?;
    if list.len() > 32 {
        return Err(ContractError::Limit);
    }
    let approved = plan.map(|p| p.networks).unwrap_or_default();
    if plan.is_some() && list.len() != approved.len() {
        return Err(ContractError::Scope);
    }
    for (i, entry) in list.iter().enumerate() {
        endpoint(s, entry, approved, pending)?;
        unique(list, i, entry, "id")?;
        let network = entry
            .required("private_network")?
            .required("private_network_id")?;
        for other in list.iter().take(i) {
            let prev = other
                .required("private_network")?
                .required("private_network_id")?;
            if network.with_text(|v| equal(prev, v))?.is_ok() {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn nats(value: &str, location: Region) -> Result<()> {
    // NATS server URLs are not HTTPS. No userinfo, lists, paths, or overrides.
    let server = value
        .strip_prefix("nats://")
        .or_else(|| value.strip_prefix("tls://"))
        .and_then(|v| v.strip_prefix("nats.mnq."))
        .and_then(|v| v.strip_suffix(":4222"))
        .ok_or(ContractError::Value)?;
    let owner = server
        .strip_suffix(".scaleway.com")
        .or_else(|| server.strip_suffix(".scw.cloud"));
    if owner != Some(location.as_str()) {
        return Err(ContractError::Scope);
    }
    Ok(())
}
