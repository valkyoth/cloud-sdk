use super::*;

mod definitions;
mod review;
mod runs;
mod secrets;
mod triggers;
pub use review::{JobChange, JobPolicy, JobSecret, Mount, Schedule};
pub use runs::{RunOutcome, RunState};

const DEFINITION: &str = "job_definition_id";

fn decision<'a>(s: Subject<'a>, track: Track) -> Result<JobChange<'a>> {
    match approval(s, track)? {
        Change::Job(change) => Ok(*change),
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn request(s: Subject<'_>, track: Track, op: &str) -> Result<()> {
    let second = track == Track::JobsAlpha2;
    match op {
        "GetJobDefinition" | "GetJobRun" => Ok(()),
        "ListJobDefinitions" => required(s, "project_id").map(|_| ()),
        "ListJobRuns" => runs::list(s),
        "ListSecrets" | "GetSecret" | "ListTriggers" | "GetTrigger" if second => Ok(()),
        "ListJobDefinitionSecrets" | "GetJobDefinitionSecret" if !second => Ok(()),
        "CreateJobDefinition" | "UpdateJobDefinition" | "DeleteJobDefinition" => {
            definitions::request(s, op, decision(s, track)?)
        }
        "StartJobDefinition" | "StopJobRun" => runs::request(s, track, op, decision(s, track)?),
        "CreateSecrets" | "UpdateSecret" | "DeleteSecret" if second => {
            secrets::request(s, op, decision(s, track)?)
        }
        "CreateJobDefinitionSecrets"
        | "UpdateJobDefinitionSecret"
        | "DeleteJobDefinitionSecret"
            if !second =>
        {
            secrets::request(s, op, decision(s, track)?)
        }
        "CreateTrigger" | "UpdateTrigger" | "DeleteTrigger" if second => {
            triggers::request(s, op, decision(s, track)?)
        }
        _ => Err(ContractError::Route),
    }
}

// Delete routes have only 204 with no representation. The common decoder enforces that.
pub(super) fn response(s: Subject<'_>, track: Track, op: &str, data: &Value) -> Result<()> {
    let second = track == Track::JobsAlpha2;
    match op {
        "ListJobDefinitions" => result::page(data, "job_definitions", |item| {
            definitions::response(s, item, second)
        }),
        "CreateJobDefinition" | "UpdateJobDefinition" | "GetJobDefinition" => {
            definitions::response(s, data, second)
        }
        "ListJobRuns" => result::page(data, "job_runs", |item| {
            runs::response(s, item, track, None)
        }),
        "GetJobRun" => runs::response(s, data, track, None),
        "StartJobDefinition" => runs::started(s, data, track, decision(s, track)?),
        "StopJobRun" => runs::response(s, data, track, Some(decision(s, track)?)),
        "ListSecrets" | "GetSecret" | "CreateSecrets" | "UpdateSecret" if second => {
            secrets::response(s, op, data, track)
        }
        "ListJobDefinitionSecrets"
        | "GetJobDefinitionSecret"
        | "CreateJobDefinitionSecrets"
        | "UpdateJobDefinitionSecret"
            if !second =>
        {
            secrets::response(s, op, data, track)
        }
        "ListTriggers" if second => {
            result::page(data, "triggers", |item| triggers::response(s, item, None))
        }
        "GetTrigger" if second => triggers::response(s, data, None),
        "CreateTrigger" | "UpdateTrigger" if second => {
            triggers::response(s, data, Some(decision(s, track)?))
        }
        _ => Err(ContractError::Route),
    }
}

fn protected_output(data: &Value) -> Result<()> {
    for field in [
        "secret",
        "secret_value",
        "secret_data",
        "secrets",
        "secret_environment_variables",
        "access_token",
        "credentials",
    ] {
        valid(data.get(field)?.is_none())?;
    }
    Ok(())
}

fn time(data: &Value, field: &str) -> Result<Option<Timestamp>> {
    result::present(data, field)?
        .map(|v| Ok(v.with_text(Timestamp::parse)??))
        .transpose()
}

fn chronology(data: &Value, fields: &[&str]) -> Result<()> {
    let mut previous = None;
    for key in fields {
        if let Some(value) = time(data, key)? {
            valid(previous.is_none_or(|v| v <= value))?;
            previous = Some(value);
        }
    }
    Ok(())
}
