use super::*;
use core::net::{Ipv4Addr, Ipv6Addr};

// Normalize only for comparison; preserve the exact selected spelling on the wire.
fn relative<'a>(name: &'a str, domain: &str) -> Result<&'a str> {
    let simple = name.strip_suffix('.').unwrap_or(name);
    if name == "@" || simple == domain {
        return Ok("@");
    }
    let label = if let Some(prefix) = simple
        .strip_suffix(domain)
        .and_then(|v| v.strip_suffix('.'))
    {
        prefix
    } else {
        // A single label or an underscored service selector can be relative.
        if simple != name || name.contains('.') && !name.contains("._") {
            return Err(ContractError::Scope);
        }
        name
    };
    if label
        .len()
        .checked_add(domain.len())
        .is_none_or(|n| n > 252)
    {
        return Err(ContractError::Limit);
    }
    for part in label.split('.') {
        slug(part.strip_prefix('_').unwrap_or(part))?;
    }
    Ok(label)
}

fn custom(s: Subject<'_>, sync: &HostingSync<'_>) -> Result<()> {
    let items = array(s, "custom_records", 128)?.ok_or(ContractError::Missing)?;
    if items.is_empty() {
        return Err(ContractError::Missing);
    }
    confirm(items.len() == sync.custom.len())?;
    for (i, (part, &(name, kind))) in items.iter().zip(sync.custom).enumerate() {
        let item = object(s, part)?;
        confirm(required(item, "name")? == name && required(item, "type")? == kind)?;
        confirm(matches!(kind, "a" | "aaaa" | "cname" | "txt" | "mx" | "ns"))?;
        let key = relative(name, sync.zone.name)?;
        for &(other, ty) in sync.custom.iter().take(i) {
            if key == relative(other, sync.zone.name)? {
                if kind == ty {
                    return Err(ContractError::Duplicate);
                }
                if kind == "cname" || ty == "cname" {
                    return Err(ContractError::Combination);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn selection(s: Subject<'_>, sync: &HostingSync<'_>) -> Result<()> {
    let keys = [
        "update_nameservers",
        "update_web_records",
        "update_mail_records",
        "update_all_records",
    ];
    let legacy = keys.iter().any(|key| s.get(key).is_some());
    let current = s.get("auto_config_domain_dns");
    let explicit = s.get("custom_records").is_some();
    match (current, legacy, explicit) {
        (None, false, false) => Err(ContractError::Missing),
        (None, false, true) => custom(s, sync),
        (Some(obj), false, false) => {
            let config = plans::dns(s)?;
            if config == HostingDns::Manual {
                confirm(flag(object(s, obj)?, "none")? == Some(true))?;
            }
            confirm(config == sync.configuration && sync.custom.is_empty())
        }
        (None, true, false) => {
            let yes = |key| -> Result<bool> { Ok(flag(s, key)?.unwrap_or(false)) };
            let [ns, web, mail, all] = keys;
            let config = plans::dns_flags(yes(ns)?, yes(web)?, yes(mail)?, yes(all)?, false)?;
            confirm(
                config != HostingDns::Manual
                    && config == sync.configuration
                    && sync.custom.is_empty(),
            )
        }
        _ => Err(ContractError::Combination),
    }
}

fn host(value: &str) -> &str {
    value.strip_suffix('.').unwrap_or(value)
}

fn hostname(value: &str) -> Result<()> {
    domain(host(value))
}

fn status(item: &Value) -> Result<bool> {
    item.required("status")?.with_text(|v| {
        identifier(v)?;
        Ok(v == "valid")
    })?
}

fn record(item: &Value, parent: &str, valid: bool) -> Result<()> {
    item.required("name")?
        .with_text(|v| relative(v, parent).map(|_| ()))??;
    if !status(item)? && valid {
        return Err(ContractError::Combination);
    }
    if i32::try_from(unsigned(item.required("ttl")?)?).is_err() {
        return Err(ContractError::Value);
    }
    if let Some(raw) = item.get("raw_data")? {
        raw.with_text(|v| {
            if v.len() > 4096 {
                Err(ContractError::Limit)
            } else {
                Ok(())
            }
        })??;
    }
    let priority = item
        .get("priority")?
        .filter(|v| v.kind() != Json::Null)
        .map(unsigned)
        .transpose()?;
    item.required("type")?.with_text(|kind| -> Result<()> {
        if (kind == "mx") != priority.is_some()
            || priority.is_some_and(|p| u16::try_from(p).is_err())
        {
            return Err(ContractError::Combination);
        }
        item.required("value")?.with_text(|value| match kind {
            "a" => value
                .parse::<Ipv4Addr>()
                .map(|_| ())
                .map_err(|_| ContractError::Value),
            "aaaa" => value
                .parse::<Ipv6Addr>()
                .map(|_| ())
                .map_err(|_| ContractError::Value),
            "cname" | "ns" | "mx" => hostname(value),
            "txt" => label(value, 4096),
            _ => Err(ContractError::Value),
        })?
    })?
}

fn duplicates(a: &Value, b: &Value, parent: &str) -> Result<()> {
    let same = a.required("name")?.with_text(|left| -> Result<bool> {
        let left = relative(left, parent)?;
        b.required("name")?
            .with_text(|right| Ok(left == relative(right, parent)?))?
    })??;
    if !same {
        return Ok(());
    }
    let cname =
        |row: &Value| -> Result<bool> { Ok(row.required("type")?.with_text(|ty| ty == "cname")?) };
    if cname(a)? || cname(b)? {
        return Err(ContractError::Combination);
    }
    let priority = |row: &Value| -> Result<Option<u64>> {
        row.get("priority")?
            .filter(|v| v.kind() != Json::Null)
            .map(unsigned)
            .transpose()
    };
    if priority(a)? != priority(b)? {
        return Ok(());
    }
    let same_value = a.required("type")?.with_text(|kind| -> Result<bool> {
        if equal(b.required("type")?, kind).is_err() {
            return Ok(false);
        }
        let other = b.required("value")?;
        Ok(a.required("value")?.with_text(|left| {
            other.with_text(|right| match kind {
                "aaaa" => left.parse::<Ipv6Addr>() == right.parse::<Ipv6Addr>(),
                "ns" | "mx" => host(left) == host(right),
                _ => left == right,
            })
        })??)
    })??;
    if same_value {
        return Err(ContractError::Duplicate);
    }
    Ok(())
}

fn legacy(v: &Value) -> Result<HostingDns> {
    let mut ns = false;
    let mut web = false;
    let mut mail = false;
    let mut all = false;
    let mut none = false;
    strings(v.array()?, 5, |value| {
        match value {
            "auto_config_nameservers" => ns = true,
            "auto_config_web_records" => web = true,
            "auto_config_mail_records" => mail = true,
            "auto_config_all_records" => all = true,
            "auto_config_none" => none = true,
            _ => return Err(ContractError::Value),
        }
        Ok(())
    })?;
    plans::dns_flags(ns, web, mail, all, none)
}

pub(super) fn check(s: Subject<'_>, action: Service<'_>, data: &Value) -> Result<()> {
    let parent = required(s, "domain")?;
    if let Some(value) = data.get("domain")? {
        equal(value, parent)?;
    }
    let valid = status(data)?;
    let records = data.required("records")?.array()?;
    if records.len() > 128 {
        return Err(ContractError::Limit);
    }
    for (i, item) in records.iter().enumerate() {
        record(item, parent, valid)?;
        for other in records.iter().take(i) {
            duplicates(item, other, parent)?;
        }
    }
    let servers = data.required("name_servers")?.array()?;
    if servers.len() > 16 {
        return Err(ContractError::Limit);
    }
    for (i, item) in servers.iter().enumerate() {
        item.required("hostname")?
            .with_text(|name| -> Result<()> {
                hostname(name)?;
                for other in servers.iter().take(i) {
                    if other
                        .required("hostname")?
                        .with_text(|v| host(name) == host(v))?
                    {
                        return Err(ContractError::Duplicate);
                    }
                }
                Ok(())
            })??;
        item.required("is_default")?.boolean()?;
        if !status(item)? && valid {
            return Err(ContractError::Combination);
        }
    }
    let current = data
        .get("auto_config_domain_dns")?
        .map(response::dns_observation)
        .transpose()?;
    let old = data
        .get("dns_config")?
        .filter(|v| v.array().is_ok_and(|v| !v.is_empty()))
        .map(legacy)
        .transpose()?;
    if let (Some(a), Some(b)) = (current, old)
        && a != b
    {
        return Err(ContractError::Combination);
    }
    if let Service::Sync(sync) = action {
        if current.or(old).ok_or(ContractError::Missing)? != sync.configuration {
            return Err(ContractError::Scope);
        }
        // A reply can include the full zone. Require every selected record
        // before accepting an aggregate "valid"; invalid remains observable.
        if valid {
            for &(name, kind) in sync.custom {
                let key = relative(name, parent)?;
                let mut found = false;
                for item in records {
                    if item.required("type")?.with_text(|ty| ty == kind)?
                        && item
                            .required("name")?
                            .with_text(|v| relative(v, parent) == Ok(key))?
                    {
                        found = true;
                        break;
                    }
                }
                if !found {
                    return Err(ContractError::Scope);
                }
            }
        }
    }
    Ok(())
}
