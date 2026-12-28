use super::*;
use Action::*;

mod config;
mod syntax;

fn check(s: Subject<'_>, r: Review<'_>, route: &View<'_, m::Route>) -> Result<()> {
    observed(route.get(m::Route::ID)?, required(s, "route_id")?)?;
    observed(route.get(m::Route::HUB_ID)?, r.parent()?)?;
    observed(route.get(m::Route::REGION)?, Region::FrPar.as_str())
}

pub(super) fn request(s: Subject<'_>, op: &str, r: Review<'_>) -> Result<Credentials> {
    let (plan, old) = match (op, r.action) {
        ("ListRoutes", InspectHub) => return Ok(Credentials::None),
        ("GetRoute", InspectRoute(id)) => {
            bind(s, "route_id", id.as_str())?;
            return Ok(Credentials::InspectRoute);
        }
        ("DeleteRoute", DestroyRoute(old)) => {
            check(s, r, old)?;
            return Ok(Credentials::None);
        }
        ("CreateRoute", CreateRoute(plan, count)) => {
            if count >= 100 {
                return Err(ContractError::Limit);
            }
            (plan, None)
        }
        ("UpdateRoute", ChangeRoute(old, plan)) => {
            check(s, r, old)?;
            (plan, Some(old))
        }
        _ => return Err(ContractError::Intent),
    };
    filters::filter(plan.topic, false)?;
    if plan.topic.contains(['+', '#']) != plan.wildcards {
        return Err(ContractError::Intent);
    }
    for (field, expected) in [(m::Route::NAME, plan.name), (m::Route::TOPIC, plan.topic)] {
        if let Some(value) = text(s, field.name())? {
            same(value == expected)?;
        } else {
            observed(old.ok_or(ContractError::Missing)?.get(field)?, expected)?;
        }
    }
    let kind = match plan.export {
        Export::Bucket { .. } => "s3_config",
        Export::Database { .. } => "db_config",
        Export::Rest { .. } => "rest_config",
    };
    for key in ["s3_config", "db_config", "rest_config"] {
        if key != kind && s.get(key).is_some() {
            return Err(ContractError::Combination);
        }
    }
    let update = s.get(kind).map(|_| object(s, kind)).transpose()?;
    if old.is_none() && update.is_none() {
        return Err(ContractError::Missing);
    }
    config::effective(old, update, plan.export)
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value, r: Review<'_>) -> Result<()> {
    match op {
        "ListRoutes" => page(data, "routes", "id", 100, |v| route(s, r, v, true)),
        "CreateRoute" | "UpdateRoute" | "GetRoute" => route(s, r, data, false),
        _ => Err(ContractError::Route),
    }
}

fn route(s: Subject<'_>, r: Review<'_>, value: &Value, summary: bool) -> Result<()> {
    resource(s, value, "routes", "route_id", Some(r.parent()?))?;
    value.required("region")?;
    let topic = value.required("topic")?;
    topic.with_text(|v| filters::filter(v, false))??;
    let key = value.required("type")?.with_text(|v| match v {
        "database" => Ok("db_config"),
        "s3" => Ok("s3_config"),
        "rest" => Ok("rest_config"),
        _ => Err(ContractError::Value),
    })??;
    for name in ["s3_config", "db_config", "rest_config"] {
        if optional(value, name)?.is_some() != (!summary && key == name) {
            return Err(ContractError::Combination);
        }
    }
    if summary {
        return Ok(());
    }
    syntax::output(key, value.required(key)?)?;
    if let CreateRoute(plan, _) | ChangeRoute(_, plan) = r.action {
        equal(topic, plan.topic)?;
        equal(value.required("name")?, plan.name)?;
        config::effective(Some(&View::new(value)?), None, plan.export)?;
    }
    Ok(())
}
