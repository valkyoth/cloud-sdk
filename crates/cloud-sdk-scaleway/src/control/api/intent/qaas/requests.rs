//! Operation-specific preflight. Never inspect a serialized workload.
use super::*;

fn tags(values: &[Part<'_>]) -> Result<()> {
    bound(values.len(), 64)?;
    for (i, item) in values.iter().enumerate() {
        let value = item.text()?;
        label(value)?;
        if previous(values, i)?
            .iter()
            .any(|old| old.text() == Ok(value))
        {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn fields(s: Subject<'_>, spec: &Spec) -> Result<()> {
    let mut patch = false;
    for field in s.fields {
        let key = field.field.name;
        let part = &field.part;
        if field.field.location == Location::Body {
            patch = true;
        }
        if field.field.location == Location::Path
            || matches!(
                key,
                "model_id" | "platform_id" | "application_id" | "session_id" | "project_id"
            )
        {
            uuid(part.text()?)?;
            continue;
        }
        match key {
            "name" | "provider_name" | "backend_name" | "deduplication_id" => label(part.text()?)?,
            "application_type" | "platform_type" | "platform_technology"
                if part.text()?.starts_with("unknown_") =>
            {
                return Err(ContractError::Value);
            }
            "tags" => tags(array(part)?)?,
            "payload" => opaque(part.text()?, PAYLOAD)?,
            "input" | "parameters" => opaque(part.text()?, OPTIONS)?,
            "description" => text(part.text()?, 4096)?,
            _ => (),
        }
    }
    if spec.method == Method::Patch && !patch {
        return Err(ContractError::Missing);
    }
    Ok(())
}

fn job(s: Subject<'_>, r: &QaasReview<'_>) -> Result<()> {
    let QaasEvidence::Session { id, platform } = r.evidence else {
        return Err(ContractError::Intent);
    };
    scoped(required(s, "session_id")?, id)?;
    consent(r.state == Some("running"))?;
    r.dimensions(platform)?;
    timing::job(s, r)?;
    if let Some(model) = body(s, "model_id") {
        scoped(model.text()?, r.model.ok_or(ContractError::Intent)?)?;
    }
    let input = Object::new(body(s, "circuit").ok_or(ContractError::Missing)?)?;
    let [first, second] = CONTENT;
    match (input.get(first), input.get(second)) {
        (Some(value), None) | (None, Some(value)) => opaque(value.text()?, PAYLOAD),
        _ => Err(ContractError::Combination),
    }
}

fn session(s: Subject<'_>, r: &QaasReview<'_>) -> Result<()> {
    let QaasEvidence::Platform(id) = r.evidence else {
        return Err(ContractError::Intent);
    };
    scoped(required(s, "platform_id")?, id)?;
    consent(r.state == Some("available"))?;
    match (body(s, "model_id"), r.model) {
        (Some(value), Some(model)) => scoped(value.text()?, model)?,
        (None, None) => (),
        _ => return Err(ContractError::Intent),
    }
    timing::session(s, r, false)
}

fn process(s: Subject<'_>, r: &QaasReview<'_>) -> Result<()> {
    let QaasEvidence::Compatibility {
        application,
        platform,
    } = r.evidence
    else {
        return Err(ContractError::Intent);
    };
    consent(r.state == Some("available"))?;
    scoped(required(s, "platform_id")?, platform)?;
    scoped(required(s, "application_id")?, application)?;
    r.dimensions(platform)
}

fn inspect(s: Subject<'_>, spec: &Spec, op: &str) -> Result<()> {
    let r = review::require(s, spec, QaasChange::Inspect)?;
    match (op, r.evidence) {
        ("GetJob" | "GetJobCircuit" | "ListJobResults", QaasEvidence::Job { id, .. }) => {
            scoped(required(s, "job_id")?, id)
        }
        ("GetBooking", QaasEvidence::Booking(id)) => scoped(required(s, "booking_id")?, id),
        ("ListSessionACLs", QaasEvidence::Session { id, .. }) => {
            scoped(required(s, "session_id")?, id)
        }
        ("ListProcessResults", QaasEvidence::Process { id, .. }) => {
            scoped(required(s, "process_id")?, id)
        }
        ("ListJobs", QaasEvidence::Session { id, .. }) if s.query("project_id").is_none() => {
            scoped(required(s, "session_id")?, id)
        }
        ("ListJobs", QaasEvidence::None)
            if s.query("project_id").is_some() && s.query("session_id").is_none() =>
        {
            Ok(())
        }
        // A public platform is not an ownership boundary. Booking replies
        // do not carry a project, so always narrow the wire query itself.
        ("ListBookings", QaasEvidence::Platform(id)) if s.query("project_id").is_some() => {
            scoped(required(s, "platform_id")?, id)
        }
        ("ListBookings", QaasEvidence::None)
            if s.query("project_id").is_some() && s.query("platform_id").is_none() =>
        {
            Ok(())
        }
        _ => Err(ContractError::Intent),
    }
}

fn transition(s: Subject<'_>, spec: &Spec, change: QaasChange) -> Result<()> {
    use QaasChange::*;
    let r = review::require(s, spec, change)?;
    let (key, id) = match (change, r.evidence) {
        (UpdateBooking, QaasEvidence::Booking(id)) => ("booking_id", id),
        (UpdateJob | CancelJob | DeleteJob, QaasEvidence::Job { id, .. }) => ("job_id", id),
        (UpdateSession | TerminateSession | DeleteSession, QaasEvidence::Session { id, .. }) => {
            ("session_id", id)
        }
        (UpdateProcess | CancelProcess | DeleteProcess, QaasEvidence::Process { id, .. }) => {
            ("process_id", id)
        }
        _ => return Err(ContractError::Intent),
    };
    scoped(required(s, key)?, id)?;
    let state = r.state.ok_or(ContractError::Intent)?;
    match change {
        UpdateBooking => consent(matches!(state, "waiting" | "validating" | "validated")),
        UpdateJob | CancelJob => consent(matches!(state, "waiting" | "running")),
        UpdateProcess | CancelProcess => consent(matches!(state, "starting" | "running")),
        DeleteJob | DeleteProcess => consent(
            matches!(state, "cancelled" | "completed" | "error")
                && (change == DeleteJob || r.dependents),
        ),
        DeleteSession => consent(state == "stopped" && r.dependents),
        TerminateSession => consent(matches!(state, "starting" | "running") && r.dependents),
        UpdateSession => {
            consent(matches!(state, "starting" | "running"))?;
            timing::session(s, r, true)
        }
        _ => Err(ContractError::Route),
    }
}

pub(super) fn check(s: Subject<'_>, spec: &Spec, op: &str) -> Result<()> {
    fields(s, spec)?;
    match op {
        "GetApplication" | "ListApplications" | "GetPlatform" | "ListPlatforms" | "GetModel"
        | "ListModels" | "GetProcess" | "ListProcesses" | "GetSession" | "ListSessions" => Ok(()),
        "ListJobs" | "GetJob" | "GetJobCircuit" | "ListJobResults" | "GetBooking"
        | "ListBookings" | "ListSessionACLs" | "ListProcessResults" => inspect(s, spec, op),
        "CreateJob" => job(s, review::require(s, spec, QaasChange::CreateJob)?),
        "CreateModel" => review::require(s, spec, QaasChange::CreateModel).map(|_| ()),
        "CreateProcess" => process(s, review::require(s, spec, QaasChange::CreateProcess)?),
        "CreateSession" => session(s, review::require(s, spec, QaasChange::CreateSession)?),
        "UpdateBooking" => transition(s, spec, QaasChange::UpdateBooking),
        "UpdateJob" => transition(s, spec, QaasChange::UpdateJob),
        "UpdateSession" => transition(s, spec, QaasChange::UpdateSession),
        "UpdateProcess" => transition(s, spec, QaasChange::UpdateProcess),
        "CancelJob" => transition(s, spec, QaasChange::CancelJob),
        "CancelProcess" => transition(s, spec, QaasChange::CancelProcess),
        "TerminateSession" => transition(s, spec, QaasChange::TerminateSession),
        "DeleteJob" => transition(s, spec, QaasChange::DeleteJob),
        "DeleteSession" => transition(s, spec, QaasChange::DeleteSession),
        "DeleteProcess" => transition(s, spec, QaasChange::DeleteProcess),
        _ => Err(ContractError::Route),
    }
}
