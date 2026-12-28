use super::*;

pub(super) fn head(s: Subject<'_>, data: &Value) -> Result<()> {
    let (change, field) = if s.get("add_new_head_stage").is_some() {
        ("add_new_head_stage", "new_stage_id")
    } else if s.get("swap_head_stage").is_some() {
        ("swap_head_stage", "new_stage_id")
    } else {
        ("remove_head_stage", "remove_stage_id")
    };
    let input = nested(s, change)?;
    let head = present(data, "head_stage")?.ok_or(ContractError::Missing)?;
    echo(
        head.required("dns_stage_id")?,
        input.get(field).ok_or(ContractError::Missing)?,
    )
}

pub(super) fn purge(s: Subject<'_>, data: &Value) -> Result<()> {
    identity(s, data, "purge_request_id")?;
    identifier(data, "pipeline_id")?;
    returned(s, data, "pipeline_id")?;
    status(data)?;
    match (present(data, "all")?, present(data, "assets")?) {
        (Some(all), None) if all.boolean()? => exact(s.get("assets").is_none()),
        (None, Some(assets)) => {
            exact(s.get("all").is_none())?;
            let actual = assets.array()?;
            if actual.is_empty() || actual.len() > 256 {
                return Err(ContractError::Limit);
            }
            for item in actual {
                item.with_text(routing::asset)??;
            }
            unique(actual, |v| Ok(v))?;
            if s.get("assets").is_some() {
                compare(actual, items(s, "assets")?)?;
            }
            Ok(())
        }
        _ => Err(ContractError::Combination),
    }
}

fn compare(actual: &[Value], expected: &[Part<'_>]) -> Result<()> {
    exact(actual.len() == expected.len())?;
    for (value, request) in actual.iter().zip(expected) {
        echo(value, request)?;
    }
    Ok(())
}

pub(super) fn rules(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    let (list, input) = match op {
        "ListRouteRules" => (rows(data, "route_rules", 100, true)?, None),
        "SearchRouteRules" => (rows(data, "route_rules", 100, false)?, None),
        "SetRouteRules" | "AddRouteRules" => {
            let list = data.required("route_rules")?.array()?;
            let request = items(s, "route_rules")?;
            if list.len() > 100 {
                return Err(ContractError::Limit);
            }
            if op == "SetRouteRules" {
                exact(list.len() == request.len())?;
            }
            (list, Some(request))
        }
        _ => return Err(ContractError::Route),
    };
    let start = if op == "AddRouteRules" {
        routing::insert_start(s)?
    } else {
        0
    };
    let mut matched = 0usize;
    for (i, rule) in list.iter().enumerate() {
        identifier(rule, "route_stage_id")?;
        returned(s, rule, "route_stage_id")?;
        let stage = rule.required("route_stage_id")?;
        let position = validation::signed(rule.required("position")?)?;
        if position < 0 {
            return Err(ContractError::Value);
        }
        for earlier in list.iter().take(i) {
            let previous = validation::signed(earlier.required("position")?)?;
            if same(stage, earlier.required("route_stage_id")?)?
                && (previous == position || (op != "SearchRouteRules" && previous > position))
            {
                return Err(ContractError::Combination);
            }
        }
        let dest = stages::link(rule, config::Kind::Route, stage)?;
        let condition = rule.required("rule_http_match")?;
        // An insertion can be returned with the pre-existing rules. Only the
        // exact reviewed consecutive positions count towards its receipt.
        let index = if op == "AddRouteRules" {
            i128::from(position)
                .checked_sub(start)
                .and_then(|n| usize::try_from(n).ok())
        } else {
            Some(i)
        };
        let request = if let Some(part) = input.and_then(|rows| index.and_then(|n| rows.get(n))) {
            matched = matched.checked_add(1).ok_or(ContractError::Limit)?;
            let row = object(s, part)?;
            exact(row.get(dest.field()).is_some())?;
            returned(row, rule, dest.field())?;
            Some(nested(row, "rule_http_match")?)
        } else {
            None
        };
        conditions(condition, request)?;
    }
    exact(input.is_none_or(|rows| rows.len() == matched))
}

fn conditions(data: &Value, input: Option<Subject<'_>>) -> Result<()> {
    let methods = present(data, "method_filters")?
        .map(Value::array)
        .transpose()?
        .unwrap_or_default();
    if methods.len() > 7 {
        return Err(ContractError::Limit);
    }
    for method in methods {
        method.with_text(routing::method)??;
    }
    unique(methods, |v| Ok(v))?;
    if let Some(req) = input {
        if req.get("method_filters").is_some() {
            compare(methods, items(req, "method_filters")?)?;
        } else {
            exact(methods.is_empty())?;
        }
    }
    for (key, kind) in [
        ("path_filter", "path_filter_type"),
        ("host_filter", "host_filter_type"),
    ] {
        let item = present(data, key)?;
        if let Some(req) = input {
            exact(item.is_some() == req.get(key).is_some())?;
        }
        if let Some(value) = item {
            equal(value.required(kind)?, "regex")?;
            value.required("value")?.with_text(|v| label(v, 1024))??;
            if let Some(req) = input {
                returned(nested(req, key)?, value, "value")?;
            }
        }
    }
    Ok(())
}
