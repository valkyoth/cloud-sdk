use super::*;
use core::net::IpAddr;

pub(super) fn filter(s: Subject<'_>) -> Result<()> {
    range(s, "recorded_after", "recorded_before", 31 * 86_400, false)?;
    if let Some(ip) = optional(s, "source_ip")? {
        valid(ip.parse::<IpAddr>().is_ok())?;
    }
    if let Some(status) = s.get("status") {
        valid((100..=599).contains(&status.integer()?))?;
    }
    valid(optional(s, "resource_type")? != Some("unknown_type"))
}

fn event(row: &Value, combined: bool) -> Result<&Value> {
    if !combined {
        return Ok(row);
    }
    match (
        present(row, "api")?,
        present(row, "auth")?,
        present(row, "system")?,
    ) {
        (Some(v), None, None) | (None, Some(v), None) | (None, None, Some(v)) => Ok(v),
        _ => Err(ContractError::Value),
    }
}

fn filters(s: Subject<'_>, v: &Value) -> Result<()> {
    if let Some(filter) = s.get("principal_id") {
        echo(v.required("principal")?.required("id")?, filter)?;
    }
    if let Some(filter) = optional(s, "source_ip")? {
        let expected = filter.parse::<IpAddr>().map_err(|_| ContractError::Value)?;
        in_scope(
            v.required("source_ip")?
                .with_text(|ip| ip.parse::<IpAddr>() == Ok(expected))?,
        )?;
    }
    for field in ["project_id", "method_name", "service_name", "product_name"] {
        if let Some(filter) = s.get(field) {
            echo(v.required(field)?, filter)?;
        }
    }
    if let Some(status) = present(v, "status_code")? {
        valid((100..=599).contains(&status.unsigned()?))?;
    }
    if let Some(filter) = s.get("status") {
        echo(v.required("status_code")?, filter)?;
    }
    if let Some(filter) = optional(s, "resource_id")? {
        let mut found = false;
        for resource in collection(v, "resources", 256)? {
            if let Some(value) = present(resource, "id")? {
                found |= value.with_text(|text| text == filter)?;
            }
        }
        in_scope(found)?;
    }
    // Resource.type (deprecated) and Resource.resource_type have different
    // vocabularies. Do not equate these or infer authority from a filter.
    Ok(())
}

pub(super) fn check(s: Subject<'_>, name: &str, data: &Value) -> Result<()> {
    let combined = name == "ListCombinedEvents";
    let key = if name == "GetLastEventsOverview" {
        "last_events"
    } else {
        "events"
    };
    let rows = collection(data, key, 100)?;
    let start = optional(s, "recorded_after")?.map(stamp).transpose()?;
    let end = optional(s, "recorded_before")?.map(stamp).transpose()?;
    let order = optional(s, "order_by")?;
    let mut previous = None;
    for (i, row) in rows.iter().enumerate() {
        let v = event(row, combined)?;
        echo(v.required("organization_id")?, field(s, "organization_id")?)?;
        check_account(s.account(), v)?;
        if let Some(project) = present(v, "project_id")? {
            project.with_text(id)??;
        }
        filters(s, v)?;
        let identity = v.required("id")?;
        identity.with_text(id)??;
        for other in rows.iter().take(i) {
            let prior = event(other, combined)?.required("id")?;
            if prior.with_text(|x| identity.with_text(|y| x == y))?? {
                return Err(ContractError::Duplicate);
            }
        }
        let time = v.required("recorded_at")?.with_text(stamp)??;
        in_scope(start.is_none_or(|t| time >= t) && end.is_none_or(|t| time <= t))?;
        if let Some(prior) = previous {
            match order {
                Some("recorded_at_desc") => valid(time <= prior)?,
                Some("recorded_at_asc") => valid(time >= prior)?,
                _ => {}
            }
        }
        previous = Some(time);
    }
    Ok(())
}
