use super::*;
use core::net::IpAddr;

mod backend;
mod policy;
mod stages;

pub(super) fn check(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        "ListNodes" => nodes(data),
        "ListPlans" => {
            let plans = rows(data, "plans", 64, true)?;
            unique(plans, |p| p.required("plan_name").map_err(Into::into))?;
            plans.iter().try_for_each(plan)
        }
        "SelectPlan" | "GetCurrentPlan" => {
            plan(data)?;
            returned(s, data, "plan_name")
        }
        "GetBilling" => billing(data),
        "GetPipeline" | "CreatePipeline" | "UpdatePipeline" => pipeline(s, data),
        "ListPipelines" | "ListPipelinesWithStages" => {
            let pipelines = rows(data, "pipelines", 100, false)?;
            if op == "ListPipelines" {
                ids(pipelines)?;
                pipelines.iter().try_for_each(|p| pipeline(s, p))
            } else {
                unique(pipelines, |v| Ok(v.required("pipeline")?.required("id")?))?;
                for item in pipelines {
                    let inner = item.required("pipeline")?;
                    pipeline(s, inner)?;
                    stages::linked(s, item, inner.required("id")?)?;
                }
                Ok(())
            }
        }
        "SetHeadStage" => policy::head(s, data),
        "ListHeadStages" => {
            let heads = rows(data, "head_stages", 100, false)?;
            unique(heads, |v| Ok(v.required("dns_stage_id")?))?;
            heads.iter().try_for_each(|v| identifier(v, "dns_stage_id"))
        }
        "GetPurgeRequest" | "CreatePurgeRequest" => policy::purge(s, data),
        "ListPurgeRequests" => {
            let requests = rows(data, "purge_requests", 100, false)?;
            ids(requests)?;
            requests.iter().try_for_each(|v| policy::purge(s, v))
        }
        "SetRouteRules" | "AddRouteRules" | "ListRouteRules" | "SearchRouteRules" => {
            policy::rules(s, op, data)
        }
        "GetVPCEndpoint" | "CreateVPCEndpoint" => endpoint(s, data),
        "SetPipelineVPCEndpoints" | "ListVPCEndpoints" => endpoints(s, data),
        "CheckDomain" | "CheckPEMChain" | "CheckLBOrigin" => {
            let valid = data.required("is_valid")?.boolean()?;
            if valid && let Some(error) = present(data, "error_type")? {
                equal(error, "unknown")?;
            }
            Ok(())
        }
        _ => stages::check(s, op, data),
    }
}

fn present<'a>(data: &'a Value, key: &str) -> Result<Option<&'a Value>> {
    Ok(data.get(key)?.filter(|v| v.kind() != Json::Null))
}

fn rows<'a>(data: &'a Value, key: &str, max: usize, complete: bool) -> Result<&'a [Value]> {
    let rows = data.required(key)?.array()?;
    if rows.len() > max {
        return Err(ContractError::Limit);
    }
    let total = validation::unsigned(data.required("total_count")?)?;
    let count = u64::try_from(rows.len()).map_err(|_| ContractError::Limit)?;
    if total < count || complete && total != count {
        return Err(ContractError::Value);
    }
    Ok(rows)
}

fn same(a: &Value, b: &Value) -> Result<bool> {
    Ok(a.with_text(|v| b.with_text(|w| v == w))??)
}

// Bound first. Compare protected identity fields in place, without caching their text.
fn unique(rows: &[Value], key: fn(&Value) -> Result<&Value>) -> Result<()> {
    for (i, item) in rows.iter().enumerate() {
        let value = key(item)?;
        for earlier in rows.iter().take(i) {
            if same(value, key(earlier)?)? {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

fn ids(rows: &[Value]) -> Result<()> {
    for row in rows {
        identifier(row, "id")?;
    }
    unique(rows, |v| Ok(v.required("id")?))
}

fn identifier(data: &Value, key: &str) -> Result<()> {
    data.required(key)?.with_text(id)?
}

fn returned(s: Subject<'_>, data: &Value, key: &str) -> Result<()> {
    if let Some(part) = s.get(key) {
        echo(data.required(key)?, part)?;
    }
    Ok(())
}

fn identity(s: Subject<'_>, data: &Value, input: &str) -> Result<()> {
    identifier(data, "id")?;
    if let Some(part) = s.path(input) {
        echo(data.required("id")?, part)?;
    }
    check_account(s.account(), data)
}

fn status(data: &Value) -> Result<()> {
    data.required("status")?.with_text(|v| label(v, 64))?
}

fn bool_field(s: Subject<'_>, data: &Value, key: &str) -> Result<()> {
    if let Some(expected) = flag(s, key)? {
        exact(data.required(key)?.boolean()? == expected)?;
    }
    Ok(())
}

fn nodes(data: &Value) -> Result<()> {
    if data.required("total_count")?.kind() != Json::Number {
        return Err(ContractError::Value);
    }
    output::visit(data, |key, _| match key {
        "nodes" | "total_count" => Ok(()),
        _ => Err(ContractError::Value),
    })?;
    for node in rows(data, "nodes", 4096, true)? {
        output::visit(node, |key, _| {
            if key == "ip" {
                Ok(())
            } else {
                Err(ContractError::Value)
            }
        })?;
        if !node
            .required("ip")?
            .with_text(|ip| ip.len() <= 45 && ip.parse::<IpAddr>().is_ok())?
        {
            return Err(ContractError::Value);
        }
    }
    Ok(())
}

fn plan(data: &Value) -> Result<()> {
    // Future plan names can be observed but never selected by default.
    data.required("plan_name")?.with_text(|v| label(v, 64))?
}

fn money(data: &Value, base: &Value) -> Result<()> {
    let currency = data.required("currency_code")?;
    exact(same(currency, base)?)?;
    let units = validation::signed(data.required("units")?)?;
    let nanos = i32::try_from(validation::signed(data.required("nanos")?)?)
        .map_err(|_| ContractError::Value)?;
    currency.with_text(|code| crate::wire::scalar::Money::new(code, units, nanos))??;
    Ok(())
}

fn billing(data: &Value) -> Result<()> {
    plan(data.required("current_plan")?)?;
    let total = data.required("total_cost")?;
    let currency = total.required("currency_code")?;
    money(total, currency)?;
    for key in [
        "plan_cost",
        "extra_pipelines_cost",
        "extra_cache_cost",
        "extra_waf_cost",
        "waf_add_on",
    ] {
        if let Some(cost) = present(data, key)? {
            money(cost, currency)?;
        }
    }
    if let Some(details) = present(data, "plans_usage_details")? {
        output::visit(details, |name, item| {
            label(name, 64)?;
            money(item.required("plan_cost")?, currency)
        })?;
    }
    Ok(())
}

fn scoped(s: Subject<'_>, data: &Value) -> Result<()> {
    equal(
        data.required("project_id")?,
        s.account().project().ok_or(ContractError::Scope)?.as_str(),
    )
}

fn pipeline(s: Subject<'_>, data: &Value) -> Result<()> {
    identity(s, data, "pipeline_id")?;
    scoped(s, data)?;
    if s.account().organization().is_some() {
        identifier(data, "organization_id")?;
    }
    status(data)?;
    data.required("name")?
        .with_text(|name| label(name, 255))??;
    // List filters are substring queries, not expected full resource names.
    if s.query("name").is_none() {
        returned(s, data, "name")?;
    }
    returned(s, data, "description")?;
    if let Some(errors) = present(data, "errors")? {
        let issues = errors.array()?;
        if issues.len() > 256 {
            return Err(ContractError::Limit);
        }
        for issue in issues {
            for name in ["code", "severity"] {
                issue
                    .required(name)?
                    .with_text(|value| label(value, 128))??;
            }
        }
    }
    if let Some(endpoints) = present(data, "vpc_endpoint_ids")? {
        let ids = endpoints.array()?;
        if ids.len() > 256 {
            return Err(ContractError::Limit);
        }
        unique(ids, |v| Ok(v))?;
        for item in ids {
            item.with_text(id)??;
        }
    }
    Ok(())
}

fn endpoint(s: Subject<'_>, data: &Value) -> Result<()> {
    identity(s, data, "vpc_endpoint_id")?;
    scoped(s, data)?;
    data.required("region")?.with_text(region)??;
    identifier(data, "private_network_id")?;
    returned(s, data, "region")?;
    returned(s, data, "private_network_id")
}

fn endpoints(s: Subject<'_>, data: &Value) -> Result<()> {
    let change = s.get("vpc_endpoint_ids").is_some();
    let endpoints = rows(
        data,
        "vpc_endpoints",
        if change { 256 } else { 100 },
        change,
    )?;
    ids(endpoints)?;
    if change {
        returned(s, data, "pipeline_id")?;
        let expected = items(s, "vpc_endpoint_ids")?;
        exact(expected.len() == endpoints.len())?;
        for v in endpoints {
            let id = v.required("id")?;
            exact(id.with_text(|key| expected.iter().any(|e| e.text() == Ok(key)))?)?;
        }
    }
    endpoints.iter().try_for_each(|v| endpoint(s, v))
}
