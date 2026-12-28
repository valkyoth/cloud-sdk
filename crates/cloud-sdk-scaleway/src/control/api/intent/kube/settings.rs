use super::*;
use crate::wire::scalar::Duration;

pub(super) fn dns(value: &str) -> Result<()> {
    if value.len() > 253
        || value.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn label(value: &str) -> Result<()> {
    if !value.is_empty()
        && (value.len() > 63
            || !value.starts_with(|c: char| c.is_ascii_alphanumeric())
            || !value.ends_with(|c: char| c.is_ascii_alphanumeric())
            || !value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn key(value: &str) -> Result<()> {
    let name = if let Some((prefix, name)) = value.split_once('/') {
        dns(prefix)?;
        name
    } else {
        value
    };
    if name.is_empty() {
        return Err(ContractError::Value);
    }
    label(name)
}

fn effect(value: &str) -> Result<()> {
    if !matches!(value, "NoSchedule" | "PreferNoSchedule" | "NoExecute") {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn grace(value: &str) -> Result<()> {
    let time = Duration::parse(value)?;
    if time < Duration::new(0, 0)? || time > Duration::new(3600, 0)? {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn maps(s: Subject<'_>, r: &KubeReview<'_>) -> Result<()> {
    let mut total = 0usize;
    for field in ["labels", "user_data", "kubelet_args"] {
        let Some(Part::Map(items)) = s.get(field) else {
            continue;
        };
        if field == "user_data" && !r.data || field == "kubelet_args" && !r.tuning {
            return Err(ContractError::Intent);
        }
        for (k, v) in items {
            match field {
                "labels" => {
                    key(k)?;
                    label(v.text()?)?;
                }
                "user_data" => {
                    file::key(k)?;
                    let Part::Bytes(bytes) = v else {
                        return Err(ContractError::Value);
                    };
                    total = total.checked_add(bytes.len()).ok_or(ContractError::Limit)?;
                    if total > file::LIMIT {
                        return Err(ContractError::Limit);
                    }
                }
                _ => {
                    string(k)?;
                    bounded(v.text()?, 4096)?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, r: &KubeReview<'_>) -> Result<()> {
    maps(s, r)?;
    if let Some(value) = text(s, "max_termination_grace_period")? {
        grace(value)?;
    }
    let mut seen = alloc::vec::Vec::new();
    for field in ["taints", "startup_taints"] {
        let Some(Part::Array(items)) = s.get(field) else {
            continue;
        };
        seen.try_reserve_exact(items.len())
            .map_err(|_| ContractError::Allocation)?;
        for p in items {
            let item = object(s, p)?;
            let name = text(item, "key")?.ok_or(ContractError::Missing)?;
            let mode = text(item, "effect")?.ok_or(ContractError::Missing)?;
            key(name)?;
            effect(mode)?;
            label(text(item, "value")?.unwrap_or_default())?;
            if seen.contains(&(name, mode)) {
                return Err(ContractError::Duplicate);
            }
            seen.push((name, mode));
        }
    }
    Ok(())
}

fn dictionary(s: Subject<'_>, item: &Value, field: &str) -> Result<()> {
    let desired = match s.get(field) {
        Some(Part::Map(values)) => Some(values),
        _ => None,
    };
    let Some(actual) = item.get(field)? else {
        return if desired.is_some() {
            Err(ContractError::Missing)
        } else {
            Ok(())
        };
    };
    let mut n = 0usize;
    output::visit(actual, |k, v| {
        n = n.checked_add(1).ok_or(ContractError::Limit)?;
        if n > 256 {
            return Err(ContractError::Limit);
        }
        if field == "labels" {
            key(k)?;
            v.with_text(label)??;
        } else {
            string(k)?;
            v.with_text(|v| bounded(v, 4096))??;
        }
        Ok(())
    })?;
    if let Some(desired) = desired {
        if n != desired.len() {
            return Err(ContractError::Scope);
        }
        for (k, v) in desired {
            echo(actual.required(k)?, v)?;
        }
    }
    Ok(())
}

fn taints(s: Subject<'_>, item: &Value, field: &str) -> Result<()> {
    let desired = match s.get(field) {
        Some(Part::Array(values)) => Some(values),
        _ => None,
    };
    let Some(actual) = item.get(field)? else {
        return if desired.is_some() {
            Err(ContractError::Missing)
        } else {
            Ok(())
        };
    };
    let list = actual.array()?;
    if list.len() > 256 {
        return Err(ContractError::Limit);
    }
    if desired.is_some_and(|p| p.len() != list.len()) {
        return Err(ContractError::Scope);
    }
    for (i, t) in list.iter().enumerate() {
        let k = t.required("key")?;
        let e = t.required("effect")?;
        k.with_text(key)??;
        e.with_text(effect)??;
        if let Some(v) = t.get("value")? {
            v.with_text(label)??;
        }
        for prev in list.iter().take(i) {
            if k.with_text(|v| equal(prev.required("key")?, v))?.is_ok()
                && e.with_text(|v| equal(prev.required("effect")?, v))?.is_ok()
            {
                return Err(ContractError::Duplicate);
            }
        }
        if let Some(values) = desired {
            let mut found = false;
            for expected in values {
                let x = object(s, expected)?;
                if selected(x, "key", t, "key").is_ok()
                    && selected(x, "effect", t, "effect").is_ok()
                {
                    let expected = text(x, "value")?.unwrap_or_default();
                    if let Some(v) = t.get("value")? {
                        equal(v, expected)?;
                    } else if !expected.is_empty() {
                        return Err(ContractError::Scope);
                    }
                    found = true;
                    break;
                }
            }
            if !found {
                return Err(ContractError::Scope);
            }
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, item: &Value) -> Result<()> {
    config::members(s, item, "tags", string)?;
    dictionary(s, item, "labels")?;
    dictionary(s, item, "kubelet_args")?;
    taints(s, item, "taints")?;
    taints(s, item, "startup_taints")?;
    let grace_key = "max_termination_grace_period";
    if let Some(value) = optional(item, grace_key)? {
        value.with_text(grace)??;
        if let Some(requested) = text(s, grace_key)?
            && value.with_text(Duration::parse)?? != Duration::parse(requested)?
        {
            return Err(ContractError::Scope);
        }
    } else if s.get(grace_key).is_some() {
        return Err(ContractError::Missing);
    }
    Ok(())
}
