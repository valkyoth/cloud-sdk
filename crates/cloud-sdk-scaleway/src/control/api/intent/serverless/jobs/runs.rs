use super::*;

mod status;
pub use status::{RunOutcome, RunState};

pub(super) fn list(s: Subject<'_>) -> Result<()> {
    if s.get(DEFINITION).is_none() {
        required(s, "project_id")?;
    }
    if let Some(state) = optional(s, "state")? {
        valid(state != "unknown_state")?;
        if s.get("states").is_some() {
            return Err(ContractError::Combination);
        }
    }
    for key in ["states", "reasons"] {
        if s.get(key).is_none() {
            continue;
        }
        let entries = array(s, key)?;
        valid(!entries.is_empty())?;
        bound(entries.len(), 16)?;
        for (i, item) in entries.iter().enumerate() {
            let value = item.text()?;
            valid(!value.starts_with("unknown_"))?;
            if entries.iter().take(i).any(|p| p.text() == Ok(value)) {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, track: Track, op: &str, review: JobChange<'_>) -> Result<()> {
    match (op, review) {
        (
            "StartJobDefinition",
            JobChange::Start {
                definition,
                replicas,
                retries,
                variables,
            },
        ) => {
            target(s, DEFINITION, definition)?;
            confirm(number(s, "replicas")? == Some(replicas))?;
            valid(track == Track::JobsAlpha2 || retries == 0)?;
            valid(retries <= definitions::MAX_RETRIES && replicas > 0)?;
            let attempts = retries.checked_add(1).ok_or(ContractError::Limit)?;
            if replicas.checked_mul(attempts).is_none_or(|v| v > 100) {
                return Err(ContractError::Limit);
            }
            definitions::commands(s)?;
            environment::plain(s, variables)
        }
        ("StopJobRun", JobChange::Stop { run, observed, .. }) => {
            target(s, "job_run_id", run)?;
            confirm(observed.can_stop(track))
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn started(
    s: Subject<'_>,
    data: &Value,
    track: Track,
    review: JobChange<'_>,
) -> Result<()> {
    let JobChange::Start { replicas, .. } = review else {
        return Err(ContractError::Intent);
    };
    protected_output(data)?;
    let rows = data.required("job_runs")?.array()?;
    bound(rows.len(), 100)?;
    // A partial or repeated result is ambiguous after dispatch. Do not retry the batch.
    scope(u32::try_from(rows.len()).ok() == Some(replicas))?;
    for (i, row) in rows.iter().enumerate() {
        response(s, row, track, Some(review))?;
        for prior in rows.iter().take(i) {
            if result::same(prior.required("id")?, row.required("id")?)? {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

fn matches_filter(s: Subject<'_>, data: &Value, key: &str, field: &str) -> Result<()> {
    if s.query(key).is_none() {
        return Ok(());
    }
    let list = array(s, key)?;
    scope(
        data.required(field)?
            .with_text(|v| list.iter().any(|entry| entry.text() == Ok(v)))?,
    )
}

pub(super) fn response(
    s: Subject<'_>,
    data: &Value,
    track: Track,
    review: Option<JobChange<'_>>,
) -> Result<()> {
    result::entity(s, data, "job_run_id", "job-runs")?;
    result::parent(s, data, DEFINITION)?;
    if let Some(JobChange::Stop { definition, .. }) = review {
        equal(data.required(DEFINITION)?, definition.as_str())?;
    }
    definitions::resources(s, data, false, track == Track::JobsAlpha2)?;
    chronology(
        data,
        &["created_at", "started_at", "terminated_at", "updated_at"],
    )?;
    if let Some(value) = result::present(data, "run_duration")? {
        let duration = value.with_text(Duration::parse)??;
        valid(duration >= Duration::new(0, 0)?)?;
    }
    if let Some(count) = result::present(data, "attempts")? {
        let max = match review {
            Some(JobChange::Start { retries, .. }) => retries,
            _ => definitions::MAX_RETRIES,
        };
        let attempts = max.checked_add(1).ok_or(ContractError::Limit)?;
        valid(validation::unsigned(count)? <= u64::from(attempts))?;
    }
    result::returned(s, data, "state")?;
    matches_filter(s, data, "states", "state")?;
    matches_filter(s, data, "reasons", "reason")?;
    let state = data.required("state")?.with_text(|v| {
        text(v, 64)?;
        Ok::<_, ContractError>(RunState::parse(v, track))
    })??;
    let ended = result::present(data, "terminated_at")?.is_some();
    let exit = result::present(data, "exit_code")?
        .map(validation::signed)
        .transpose()?;
    let reason = result::present(data, "reason")?;
    let has_reason = if let Some(value) = reason {
        value.with_text(|v| v != "unknown_reason" && !v.is_empty())?
    } else {
        false
    };
    if let Some(error) = result::present(data, "error_message")? {
        let size = error.with_text(str::len)?;
        bound(size, 4096)?;
        valid(state != RunState::Succeeded || size == 0)?;
    }
    match state {
        RunState::Succeeded => valid(exit.is_none_or(|v| v == 0) && !has_reason),
        RunState::Failed | RunState::InternalError => valid(exit != Some(0)),
        RunState::Interrupted | RunState::Canceled => {
            if has_reason {
                equal(data.required("reason")?, "cancellation")?;
            }
            Ok(())
        }
        RunState::Unknown => Ok(()),
        _ => valid(!ended && exit.is_none()),
    }
}
