use super::*;
use crate::identity::{Region, Zone};

pub(super) fn request(s: Subject<'_>, op: &str) -> Result<()> {
    match op {
        "ListGracePeriods" => id(required(s, "user_id")?),
        "ListLogs" => {
            if let Some(text) = optional(s, "search")? {
                label(text, 1_024)?;
            }
            if let (Some(after), Some(before)) = (
                optional(s, "created_after")?,
                optional(s, "created_before")?,
            ) && Timestamp::parse(after)? >= Timestamp::parse(before)?
            {
                return Err(ContractError::Combination);
            }
            Ok(())
        }
        "ListQuota" => {
            if let Some(Part::Array(names)) = s.query("quotum_names") {
                unique(names, 1_000, rules::name)?;
            }
            Ok(())
        }
        "GetQuotum" => rules::name(required(s, "quotum_name")?),
        "GetLog" | "ListPermissionSets" => Ok(()),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        "ListGracePeriods" => {
            for item in rows(data, "grace_periods", "type", rules::name)? {
                let start = item.required("created_at")?.with_text(Timestamp::parse)??;
                let end = item.required("expires_at")?.with_text(Timestamp::parse)??;
                if end < start {
                    return Err(ContractError::Value);
                }
            }
            Ok(())
        }
        "ListPermissionSets" => {
            let sets = rows(data, "permission_sets", "name", rules::name)?;
            unique_values(sets, Some("id"), id)?;
            for item in sets {
                item.required("scope_type")?.with_text(rules::name)??;
                if let Some(categories) = present(item, "categories")? {
                    unique_values(categories.array()?, None, |value| label(value, 255))?;
                }
            }
            Ok(())
        }
        "ListLogs" => {
            for item in rows(data, "logs", "id", id)? {
                log(s, item)?;
            }
            Ok(())
        }
        "GetLog" => {
            target(s, "log_id", data, "id")?;
            log(s, data)
        }
        "ListQuota" => {
            for item in rows(data, "quota", "name", rules::name)? {
                in_filter(s, "quotum_names", item.required("name")?)?;
                quota(item)?;
            }
            Ok(())
        }
        "GetQuotum" => {
            target(s, "quotum_name", data, "name")?;
            quota(data)
        }
        _ => Err(ContractError::Route),
    }
}

fn log(s: Subject<'_>, data: &Value) -> Result<()> {
    let org = s.account().organization().ok_or(ContractError::Scope)?;
    equal(data.required("organization_id")?, org.as_str())?;
    for name in ["action", "resource_type"] {
        if let Some(filter) = s.query(name) {
            echo(data.required(name)?, filter)?;
        }
    }
    for (name, after) in [("created_after", true), ("created_before", false)] {
        if let Some(bound) = optional(s, name)? {
            let observed = data.required("created_at")?.with_text(Timestamp::parse)??;
            let bound = Timestamp::parse(bound)?;
            exact(if after {
                observed >= bound
            } else {
                observed <= bound
            })?;
        }
    }
    Ok(())
}

fn has_limit(data: &Value) -> Result<bool> {
    if let Some(value) = present(data, "unlimited")? {
        if !value.boolean()? {
            return Err(ContractError::Combination);
        }
        return Ok(true);
    }
    Ok(present(data, "limit")?.is_some())
}

fn quota(data: &Value) -> Result<()> {
    let limits = present(data, "limits")?
        .map(Value::array)
        .transpose()?
        .unwrap_or_default();
    if !has_limit(data)? && limits.is_empty() {
        return Err(ContractError::Missing);
    }
    if limits.len() > 1_000 {
        return Err(ContractError::Limit);
    }
    let mut seen = alloc::vec::Vec::new();
    seen.try_reserve_exact(limits.len())
        .map_err(|_| ContractError::Allocation)?;
    for item in limits {
        if !has_limit(item)? {
            return Err(ContractError::Missing);
        }
        let (kind, location) = if let Some(region) = present(item, "region")? {
            let value = region
                .with_text(Region::parse)?
                .map_err(|_| ContractError::Value)?;
            ("region", Locality::Regional(value))
        } else if let Some(zone) = present(item, "zone")? {
            let value = zone
                .with_text(Zone::parse)?
                .map_err(|_| ContractError::Value)?;
            ("zone", Locality::Zonal(value))
        } else if item.required("global")?.boolean()? {
            ("global", Locality::Global)
        } else {
            return Err(ContractError::Combination);
        };
        if let Some(expected) = data.get("locality_type")? {
            equal(expected, kind)?;
        }
        if seen.contains(&location) {
            return Err(ContractError::Duplicate);
        }
        seen.push(location);
    }
    Ok(())
}
