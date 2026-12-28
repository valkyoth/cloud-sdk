//! Cross-check current state against the action, not merely the HTTP status.
use super::*;

fn state<'a>(item: &'a Value, accepted: &[&str]) -> Result<&'a Value> {
    let value = item.required("status")?;
    checked(value, label)?;
    if !accepted.is_empty() && !value.with_text(|v| accepted.contains(&v))? {
        return Err(ContractError::Combination);
    }
    if let Some(message) = present(item, "progress_message")? {
        bound(message.with_text(str::len)?, 4096)?;
    }
    Ok(value)
}

fn tags(s: Subject<'_>, v: &Value) -> Result<()> {
    let list = present(v, "tags")?
        .map(Value::array)
        .transpose()?
        .unwrap_or_default();
    bound(list.len(), 64)?;
    for (i, item) in list.iter().enumerate() {
        checked(item, label)?;
        unique(previous(list, i)?, item, None)?;
    }
    if let Some(wanted) = s.get("tags") {
        let filter = array(wanted)?;
        if body(s, "tags").is_some()
            && (filter.len() != list.len() || present(v, "tags")?.is_none())
        {
            return Err(ContractError::Scope);
        }
        for tag in filter {
            if !list.iter().any(|entry| echo(entry, tag).is_ok()) {
                return Err(ContractError::Scope);
            }
        }
    }
    Ok(())
}

fn model(s: Subject<'_>, op: &str, v: &Value) -> Result<()> {
    let actual = present(v, "model_id")?;
    if let Some(id) = actual {
        checked(id, uuid)?
    }
    if matches!(op, "CreateSession" | "CreateJob") {
        match (actual, review::current(s)?.model) {
            (Some(id), Some(wanted)) => equal(id, wanted.as_str())?,
            (None, None) => (),
            _ => return Err(ContractError::Scope),
        }
    }
    if let Some(params) = present(v, "parameters")? {
        bound(params.with_text(str::len)?, OPTIONS)?;
        if let Some(expected) = body(s, "parameters") {
            echo(params, expected)?
        }
    }
    Ok(())
}

pub(super) fn job(s: Subject<'_>, op: &str, v: &Value) -> Result<()> {
    identifier(s, v, "jobs", "job_id")?;
    let parent = v.required("session_id")?;
    checked(parent, uuid)?;
    selected(s, v, "session_id")?;
    if matches!(op, "GetJob" | "UpdateJob" | "CancelJob") {
        let QaasEvidence::Job { session, .. } = review::current(s)?.evidence else {
            return Err(ContractError::Intent);
        };
        equal(parent, session.as_str())?;
    }
    checked(v.required("name")?, label)?;
    selected(s, v, "name")?;
    tags(s, v)?;
    model(s, op, v)?;
    let allowed: &[&str] = match op {
        "CancelJob" => &["cancelling", "cancelled"],
        "CreateJob" | "UpdateJob" => &[
            "waiting",
            "running",
            "completed",
            "cancelled",
            "error",
            "cancelling",
        ],
        _ => &[],
    };
    let status = state(v, allowed)?;
    let terminal = status.with_text(|st| matches!(st, "completed" | "cancelled" | "error"))?;
    if let Some(data) = present(v, "result_distribution")? {
        if !terminal {
            return Err(ContractError::Combination);
        }
        bound(data.with_text(str::len)?, PAYLOAD)?;
    }
    if let Some(duration) = timing::observed(v, "job_duration")? {
        if !terminal {
            return Err(ContractError::Combination);
        }
        if let Some(maximum) = timing::submitted(s, "max_duration")?
            && duration > maximum
        {
            return Err(ContractError::Limit);
        }
    }
    timing::chronology(v, &["created_at", "started_at", "updated_at"])?;
    if status.with_text(|st| st == "waiting")? && present(v, "started_at")?.is_some() {
        return Err(ContractError::Combination);
    }
    Ok(())
}

pub(super) fn session(s: Subject<'_>, op: &str, v: &Value) -> Result<()> {
    identifier(s, v, "sessions", "session_id")?;
    ownership(s, v)?;
    checked(v.required("platform_id")?, uuid)?;
    selected(s, v, "platform_id")?;
    if matches!(op, "UpdateSession" | "TerminateSession") {
        let QaasEvidence::Session { platform, .. } = review::current(s)?.evidence else {
            return Err(ContractError::Intent);
        };
        equal(v.required("platform_id")?, platform.as_str())?;
    }
    checked(v.required("name")?, label)?;
    selected(s, v, "name")?;
    selected(s, v, "deduplication_id")?;
    if let Some(key) = v.get("deduplication_id")? {
        bound(key.with_text(str::len)?, 255)?
    }
    tags(s, v)?;
    model(s, op, v)?;
    let allowed: &[&str] = match op {
        "TerminateSession" => &["stopping", "stopped"],
        "CreateSession" | "UpdateSession" => &["starting", "running", "stopping", "stopped"],
        _ => &[],
    };
    let status = state(v, allowed)?;
    let stopped = status.with_text(|st| st == "stopped")?;
    if !stopped && present(v, "terminated_at")?.is_some() {
        return Err(ContractError::Combination);
    }
    if stopped
        && let Some(n) = v.get("waiting_job_count")?
        && validation::unsigned(n)? != 0
    {
        return Err(ContractError::Combination);
    }
    if let Some(id) = present(v, "booking_id")? {
        checked(id, uuid)?;
        if op == "CreateSession" && body(s, "booking_demand").is_none() {
            return Err(ContractError::Scope);
        }
    }
    if let Some(id) = present(v, "origin_id")? {
        checked(id, uuid)?
    }
    if let Some(kind) = v.get("origin_type")?
        && kind.with_text(|st| st == "process")?
    {
        if op == "CreateSession" {
            return Err(ContractError::Scope);
        }
        checked(v.required("origin_id")?, uuid)?;
    }
    timing::chronology(v, &["created_at", "started_at", "terminated_at"])?;
    timing::chronology(v, &["created_at", "updated_at"])?;
    timing::session_reply(s, v, op)
}

pub(super) fn process(s: Subject<'_>, op: &str, v: &Value) -> Result<()> {
    identifier(s, v, "processes", "process_id")?;
    ownership(s, v)?;
    checked(v.required("name")?, label)?;
    selected(s, v, "name")?;
    tags(s, v)?;
    for key in ["application_id", "platform_id"] {
        if let Some(id) = present(v, key)? {
            checked(id, uuid)?
        }
        selected(s, v, key)?;
    }
    if matches!(op, "UpdateProcess" | "CancelProcess") {
        let QaasEvidence::Process {
            application,
            platform,
            ..
        } = review::current(s)?.evidence
        else {
            return Err(ContractError::Intent);
        };
        equal(v.required("application_id")?, application.as_str())?;
        equal(v.required("platform_id")?, platform.as_str())?;
    }
    if let Some(sessions) = v.get("attached_session_ids")? {
        catalog::ids(sessions.array()?)?
    }
    if let Some(input) = present(v, "input")? {
        bound(input.with_text(str::len)?, OPTIONS)?;
        if let Some(expected) = body(s, "input") {
            echo(input, expected)?
        }
    }
    let allowed: &[&str] = match op {
        "CancelProcess" => &["cancelling", "cancelled"],
        "CreateProcess" | "UpdateProcess" => &[
            "starting",
            "running",
            "completed",
            "error",
            "cancelling",
            "cancelled",
        ],
        _ => &[],
    };
    let status = state(v, allowed)?;
    if let Some(progress) = present(v, "progress")? {
        let n = progress.unsigned()?;
        if n > 1 || n == 0 && status.with_text(|st| st == "completed")? {
            return Err(ContractError::Combination);
        }
    }
    if present(v, "finished_at")?.is_some()
        && !status.with_text(|st| matches!(st, "completed" | "error" | "cancelled"))?
    {
        return Err(ContractError::Combination);
    }
    timing::chronology(v, &["created_at", "started_at", "finished_at"])?;
    timing::chronology(v, &["created_at", "updated_at"])
}

pub(super) fn booking(s: Subject<'_>, op: &str, v: &Value) -> Result<()> {
    identifier(s, v, "bookings", "booking_id")?;
    let allowed: &[&str] = if op == "UpdateBooking" {
        &["waiting", "validating", "validated"]
    } else {
        &[]
    };
    state(v, allowed)?;
    if let Some(desc) = v.get("description")? {
        bound(desc.with_text(str::len)?, 4096)?
    }
    selected(s, v, "description")?;
    if let Some(platform) = v.get("platform_id")? {
        checked(platform, uuid)?;
        if let Some(expected) = s.query("platform_id") {
            echo(platform, expected)?
        }
    }
    timing::booking(v)
}
