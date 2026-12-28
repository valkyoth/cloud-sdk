use super::*;
use policy::count;

pub(super) fn validate(s: Subject<'_>, action: &str, data: &Value) -> Result<()> {
    match action {
        "GetGroup" | "CreateGroup" | "UpdateGroup" | "DeleteGroup" | "RefreshGroup" => {
            group(s, action, data)
        }
        "ListGroups" => resources::page(data, "group_summaries", "id", |item| {
            identity(s, item)?;
            resources::constraints(item, "minimum_size", "maximum_size")?;
            for field in ["template_id", "load_balancer_id"] {
                if let Some(expected) = s.query(field) {
                    echo(item.required(field)?, expected)?;
                }
            }
            check_text(item, &["load_balancer_id"], id)?;
            if let Some(latest) = optional(item, "latest_open_alert")? {
                alert(s, latest, Some(item))?;
            }
            Ok(())
        }),
        "ListServers" => resources::page(data, "servers", "server_id", |server| {
            server.required("server_id")?.with_text(id)?
        }),
        "ListAlerts" => {
            for entry in page(data, "alerts")? {
                alert(s, entry, None)?;
            }
            Ok(())
        }
        "ListLogs" => {
            let from = log_time(s, "start_time")?;
            let until = log_time(s, "end_time")?;
            for entry in page(data, "logs")? {
                let timestamp = time(entry, "timestamp")?.ok_or(ContractError::Missing)?;
                interval(from, Some(timestamp))?;
                interval(Some(timestamp), until)?;
                entry.required("message")?.with_text(|_| ())?;
            }
            Ok(())
        }
        _ => Err(ContractError::Route),
    }
}

fn page<'a>(data: &'a Value, field: &str) -> Result<&'a [Value]> {
    let entries = data.required(field)?.array()?;
    if entries.len() > 100 {
        return Err(ContractError::Limit);
    }
    Ok(entries)
}

fn time(item: &Value, field: &str) -> Result<Option<Timestamp>> {
    optional(item, field)?
        .map(|v| Ok(v.with_text(Timestamp::parse)??))
        .transpose()
}

fn alert(s: Subject<'_>, entry: &Value, parent: Option<&Value>) -> Result<()> {
    let group = entry.required("group_id")?;
    group.with_text(id)??;
    if let Some(parent) = parent {
        parent
            .required("id")?
            .with_text(|text| equal(group, text))??;
        if optional(entry, "closed_at")?.is_some() {
            return Err(ContractError::Combination);
        }
    }
    matches_filter(s, group, "group_id")?;
    let opened = time(entry, "opened_at")?;
    let closed = time(entry, "closed_at")?;
    if closed.is_some() && opened.is_none() {
        return Err(ContractError::Missing);
    }
    interval(opened, closed)
}

fn identity(s: Subject<'_>, data: &Value) -> Result<()> {
    resources::identity(s, data, "groups")?;
    equal(data.required("project_id")?, project(s)?)?;
    data.required("template_id")?.with_text(id)??;
    data.required("status")?.with_text(name)??;
    interval(time(data, "created_at")?, time(data, "updated_at")?)
}

fn group(s: Subject<'_>, action: &str, data: &Value) -> Result<()> {
    identity(s, data)?;
    if action != "CreateGroup" {
        matches_path(s, data, "id", "group_id")?;
    }
    let b = BodyFields(s.fields);
    for field in ["template_id", "name"] {
        if let Some(expected) = b.value(field) {
            echo(data.required(field)?, expected)?;
        }
    }
    let policy = data.required("scaling_policy")?;
    let limits = policy::observed(policy)?;
    let target = count(data, "target_size")?;
    let _ = count(data, "current_size")?;
    if data.required("status")?.with_text(|v| v == "active")? && !limits.contains(target) {
        return Err(ContractError::Combination);
    }
    if let Some(changes) = b.nested("scaling_policy_spec")? {
        for field in ["minimum_size", "maximum_size"] {
            if let Some(expected) = changes.value(field) {
                echo(policy.required(field)?, expected)?;
            }
        }
        for (setting, field) in [
            ("fixed_size", "size"),
            ("cpu_target", "target_avg_percent"),
            ("memory_target", "target_avg_percent"),
        ] {
            if let Some(change) = changes.nested(setting)? {
                echo(
                    policy.required(setting)?.required(field)?,
                    change.value(field).ok_or(ContractError::Missing)?,
                )?;
            }
        }
    }
    for (event, field) in [
        ("last_scale_out_at", "scale_out_cooldown"),
        ("last_scale_in_at", "scale_in_cooldown"),
    ] {
        let start = time(data, event)?;
        interval(time(data, "created_at")?, start)?;
        if let Some(value) = optional(policy, field)? {
            let delay = value.with_text(duration)??;
            if let Some(start) = start {
                ready_at(start, delay)?;
            }
        }
    }
    check_array(data, "open_alerts", |entry| alert(s, entry, Some(data)))?;
    let observed = optional(data, "load_balancer_configuration")?;
    if let Some(cfg) = observed {
        balancer(cfg)?;
    }
    if let Some(requested) = b.nested("load_balancer_configuration_spec")?
        && let Some(expected) = requested.text("load_balancer_id")?
    {
        if expected.is_empty() {
            if observed.is_some() {
                return Err(ContractError::Combination);
            }
        } else {
            equal(
                observed
                    .ok_or(ContractError::Missing)?
                    .required("load_balancer_id")?,
                expected,
            )?;
        }
    }
    Ok(())
}

fn balancer(item: &Value) -> Result<()> {
    item.required("load_balancer_id")?.with_text(id)??;
    check_array(item, "backends", |entry| {
        entry.required("backend_id")?.with_text(id)??;
        check_text(entry, &["private_network_id"], id)
    })?;
    if let Some(healing) = optional(item, "auto_healing")?
        && let Some(value) = optional(healing, "grace_period")?
    {
        value.with_text(duration)??;
    }
    Ok(())
}
