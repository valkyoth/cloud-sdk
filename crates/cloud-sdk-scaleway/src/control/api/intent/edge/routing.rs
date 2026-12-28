use super::*;
use crate::endpoint::ReturnedUrl;
use cloud_sdk::transport::RequestTarget;

pub(super) fn check(s: Subject<'_>, op: &str, change: EdgeChange<'_>) -> Result<()> {
    match (op, change) {
        ("SetHeadStage", EdgeChange::AddHead(pipeline, head)) => {
            target(s, "pipeline_id", pipeline)?;
            target(nested(s, "add_new_head_stage")?, "new_stage_id", head)
        }
        ("SetHeadStage", EdgeChange::RemoveHead(pipeline, head)) => {
            target(s, "pipeline_id", pipeline)?;
            target(nested(s, "remove_head_stage")?, "remove_stage_id", head)
        }
        ("SetHeadStage", EdgeChange::SwapHead(pipeline, old, new)) => {
            if old == new {
                return Err(ContractError::Combination);
            }
            target(s, "pipeline_id", pipeline)?;
            let swap = nested(s, "swap_head_stage")?;
            target(swap, "current_stage_id", old)?;
            target(swap, "new_stage_id", new)
        }
        ("CreatePurgeRequest", EdgeChange::PurgeAll(pipeline)) => {
            target(s, "pipeline_id", pipeline)?;
            confirm(flag(s, "all")? == Some(true) && s.get("assets").is_none())
        }
        ("CreatePurgeRequest", EdgeChange::PurgeAssets(pipeline, expected)) => {
            target(s, "pipeline_id", pipeline)?;
            let assets = items(s, "assets")?;
            if assets.is_empty() || s.get("all").is_some() {
                return Err(ContractError::Combination);
            }
            distinct(assets, 256, asset)?;
            compare(assets, expected)
        }
        ("SetRouteRules", EdgeChange::ClearRules(stage)) => {
            target(s, "route_stage_id", stage)?;
            confirm(items(s, "route_rules")?.is_empty())
        }
        ("SetRouteRules", EdgeChange::ReplaceRules(stage, expected)) => {
            target(s, "route_stage_id", stage)?;
            rules(s, stage, expected)
        }
        ("AddRouteRules", EdgeChange::AddRules(stage, anchor, expected)) => {
            target(s, "route_stage_id", stage)?;
            let position = match (s.get("before_position"), s.get("after_position")) {
                (Some(part), None) => EdgePosition::Before(index(part)?),
                (None, Some(part)) => EdgePosition::After(index(part)?),
                _ => return Err(ContractError::Combination),
            };
            confirm(position == anchor)?;
            let last = insert_start(s)?
                .checked_add(i128::try_from(expected.len()).map_err(|_| ContractError::Limit)?)
                .and_then(|n| n.checked_sub(1))
                .ok_or(ContractError::Limit)?;
            if i32::try_from(last).is_err() {
                return Err(ContractError::Limit);
            }
            rules(s, stage, expected)
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn insert_start(s: Subject<'_>) -> Result<i128> {
    if let Some(part) = s.get("after_position") {
        part.integer()?.checked_add(1).ok_or(ContractError::Limit)
    } else {
        s.get("before_position")
            .ok_or(ContractError::Combination)?
            .integer()
    }
}

fn index(part: &Part<'_>) -> Result<u64> {
    let value = u64::try_from(part.integer()?).map_err(|_| ContractError::Value)?;
    if i32::try_from(value).is_err() {
        return Err(ContractError::Value);
    }
    Ok(value)
}

pub(super) fn asset(value: &str) -> Result<()> {
    label(value, 2048)?;
    let path = if let Some(rest) = value.strip_prefix("https://") {
        ReturnedUrl::new(value).map_err(|_| ContractError::Value)?;
        let (host, path) = rest.split_at(rest.find('/').ok_or(ContractError::Value)?);
        domain(host)?;
        path
    } else {
        RequestTarget::new(value).map_err(|_| ContractError::Value)?;
        value
    };
    if path.contains("//")
        || path.contains(['*', '%', '\\', '#'])
        || path
            .split('?')
            .next()
            .is_some_and(|p| p.split('/').any(|v| matches!(v, "." | "..")))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn compare(supplied: &[Part<'_>], reviewed: &[&str]) -> Result<()> {
    confirm(supplied.len() == reviewed.len())?;
    for (part, expected) in supplied.iter().zip(reviewed) {
        confirm(part.text()? == *expected)?;
    }
    Ok(())
}

pub(super) fn method(name: &str) -> Result<()> {
    if matches!(
        name,
        "get" | "post" | "put" | "patch" | "delete" | "head" | "options"
    ) {
        Ok(())
    } else {
        Err(ContractError::Value)
    }
}

fn filter<'a>(s: Subject<'a>, field: &str, kind: &str) -> Result<Option<&'a str>> {
    if s.get(field).is_none() {
        return Ok(None);
    }
    let rule = nested(s, field)?;
    if required(rule, kind)? != "regex" {
        return Err(ContractError::Value);
    }
    let value = required(rule, "value")?;
    label(value, 1024)?;
    Ok(Some(value))
}

fn rules(s: Subject<'_>, stage: ResourceId<'_>, expected: &[EdgeRule<'_>]) -> Result<()> {
    let supplied = items(s, "route_rules")?;
    if supplied.is_empty() || supplied.len() > 100 {
        return Err(ContractError::Limit);
    }
    confirm(supplied.len() == expected.len())?;
    let mut catch_all = false;
    for (i, (part, rule)) in supplied.iter().zip(expected).enumerate() {
        if catch_all {
            return Err(ContractError::Combination);
        }
        let entry = object(s, part)?;
        config::forward(entry, config::Kind::Route, Some(rule.next), true)?;
        if rule.next.parts().1 == stage {
            return Err(ContractError::Combination);
        }
        let condition = nested(entry, "rule_http_match")?;
        let methods = if condition.get("method_filters").is_some() {
            items(condition, "method_filters")?
        } else {
            &[]
        };
        distinct(methods, 7, method)?;
        compare(methods, rule.methods)?;
        confirm(
            filter(condition, "path_filter", "path_filter_type")? == rule.path
                && filter(condition, "host_filter", "host_filter_type")? == rule.host,
        )?;
        catch_all = methods.is_empty() && rule.path.is_none() && rule.host.is_none();
        if expected.iter().take(i).any(|seen| {
            seen.path == rule.path
                && seen.host == rule.host
                && seen.methods.len() == rule.methods.len()
                && seen.methods.iter().all(|m| rule.methods.contains(m))
        }) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}
