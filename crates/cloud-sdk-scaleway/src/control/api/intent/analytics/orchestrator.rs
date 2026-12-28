//! Data Orchestrator v1alpha2. DSL and task data are protected, not interpreted locally.
use super::*;

mod definitions;
mod environment;
mod review;
mod runs;
mod schedule;
mod tasks;
pub use review::{Action, Overlap, Run, Schedule, Settings, Snapshot};
pub use runs::State;

const DEFINITION: &str = "workflow_definition_id";
const VERSION: &str = "workflow_version_id";
const RUN: &str = "workflow_run_id";

fn decision(s: Subject<'_>) -> Result<Action<'_>> {
    match reviewed(s)? {
        Change::Workflow(action) => Ok(action),
        _ => Err(ContractError::Intent),
    }
}

fn window(s: Subject<'_>) -> Result<(Option<Timestamp>, Option<Timestamp>)> {
    let before = optional(s, "created_before")?
        .map(Timestamp::parse)
        .transpose()?;
    let after = optional(s, "created_after")?
        .map(Timestamp::parse)
        .transpose()?;
    if let (Some(a), Some(b)) = (after, before) {
        valid(a < b)?;
    }
    Ok((after, before))
}

fn dates(s: Subject<'_>, data: &Value) -> Result<()> {
    let (after, before) = window(s)?;
    if after.is_some() || before.is_some() {
        let created = response::timestamp(data, "created_at")?.ok_or(ContractError::Missing)?;
        scope(after.is_none_or(|v| created > v) && before.is_none_or(|v| created < v))?;
    }
    Ok(())
}

fn filter(s: Subject<'_>, key: &str, data: &Value, field: &str) -> Result<()> {
    if let Some(Part::Array(values)) = s.query(key) {
        scope(
            data.required(field)?
                .with_text(|v| values.iter().any(|entry| entry.text() == Ok(v)))?,
        )?;
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, op: &str) -> Result<()> {
    match op {
        "GetWorkflowDefinition" | "GetWorkflowRun" => Ok(()),
        "ListWorkflowDefinitions" | "ListWorkflowRuns" => window(s).map(|_| ()),
        "CreateWorkflowDefinition"
        | "UpdateWorkflowDefinition"
        | "UpdateWorkflowVersion"
        | "DeleteWorkflowDefinition" => definitions::request(s, op, decision(s)?),
        "StartWorkflowDefinition"
        | "PauseWorkflowRun"
        | "ResumeWorkflowRun"
        | "TerminateWorkflowRun"
        | "DeleteWorkflowRun" => runs::request(s, op, decision(s)?),
        _ => Err(ContractError::Route),
    }
}
pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        "ListWorkflowDefinitions" => response::page(data, "workflow_definitions", "id", |item| {
            definitions::definition(s, item, None)
        }),
        "GetWorkflowDefinition" => definitions::definition(s, data, None),
        "CreateWorkflowDefinition" | "UpdateWorkflowDefinition" => {
            definitions::definition(s, data, Some(decision(s)?))
        }
        "UpdateWorkflowVersion" => definitions::edited(s, data, decision(s)?),
        "ListWorkflowRuns" => response::page(data, "workflow_runs", "id", |item| {
            runs::response(s, item, None)
        }),
        "GetWorkflowRun" => runs::response(s, data, None),
        "StartWorkflowDefinition"
        | "PauseWorkflowRun"
        | "ResumeWorkflowRun"
        | "TerminateWorkflowRun" => runs::response(s, data, Some(decision(s)?)),
        _ => Err(ContractError::Route),
    }
}
