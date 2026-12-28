use super::*;
use crate::control::data_orchestrator::v1alpha2::api::WorkflowRun;

/// Observed state. A terminal label without a termination timestamp is unconfirmed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum State {
    /// Initialized, validated or queued.
    Queued,
    /// Currently running.
    Running,
    /// Pause requested, not paused yet.
    Pausing,
    /// Suspended and eligible for a separately approved resume.
    Paused,
    /// Termination in progress. Tasks may still execute.
    Interrupting,
    /// Interrupted with termination evidence.
    Interrupted,
    /// Failed with termination evidence.
    Failed,
    /// Completed with termination evidence.
    Succeeded,
    /// Unknown or missing terminal evidence.
    Unconfirmed,
}
impl State {
    fn parse(v: &str, ended: bool) -> Self {
        match v {
            "initialized" | "validated" | "queued" => Self::Queued,
            "running" => Self::Running,
            "pausing" => Self::Pausing,
            "paused" => Self::Paused,
            "interrupting" => Self::Interrupting,
            "interrupted" if ended => Self::Interrupted,
            "succeeded" if ended => Self::Succeeded,
            "failed" if ended => Self::Failed,
            _ => Self::Unconfirmed,
        }
    }

    /// Whether this individual run has confirmed termination, not a guarantee of rollback.
    #[must_use]
    pub const fn terminal(self) -> bool {
        matches!(self, Self::Interrupted | Self::Failed | Self::Succeeded)
    }
}
impl View<'_, WorkflowRun> {
    /// Observe termination from the run, never just from an action's HTTP status.
    pub fn workflow_state(&self) -> Result<State> {
        let ended = matches!(self.get(WorkflowRun::TERMINATED_AT)?, Presence::Value(_));
        self.get(WorkflowRun::STATUS)?
            .required()?
            .inspect(|v| State::parse(v, ended))
    }
}

pub(super) fn request(s: Subject<'_>, op: &str, review: Action<'_>) -> Result<()> {
    let (run, allowed) = match (op, review) {
        (
            "StartWorkflowDefinition",
            Action::Start {
                source,
                verbose,
                variables,
            },
        ) => {
            target(s, DEFINITION, source.definition)?;
            confirm(flag(s, "verbose")? == verbose)?;
            return environment::check(s, variables);
        }
        ("PauseWorkflowRun", Action::Pause(run)) => (run, run.state == State::Running),
        ("ResumeWorkflowRun", Action::Resume(run)) => (run, run.state == State::Paused),
        ("TerminateWorkflowRun", Action::Terminate(run)) => (
            run,
            matches!(
                run.state,
                State::Running | State::Queued | State::Paused | State::Pausing
            ),
        ),
        ("DeleteWorkflowRun", Action::DeleteRun(run)) => (run, run.state.terminal()),
        _ => return Err(ContractError::Intent),
    };
    target(s, RUN, run.id)?;
    confirm(allowed)
}

pub(super) fn lifecycle(data: &Value) -> Result<State> {
    response::chronology(data, &["created_at", "terminated_at", "updated_at"])?;
    if let Some(duration) = response::present(data, "duration")? {
        valid(duration.with_text(Duration::parse)?? >= Duration::new(0, 0)?)?;
    }
    let ended = response::present(data, "terminated_at")?.is_some();
    let (state, success) = data.required("status")?.with_text(|v| {
        text(v, 64)?;
        Ok::<_, ContractError>((State::parse(v, ended), v == "succeeded"))
    })??;
    valid(!ended || state.terminal() || state == State::Unconfirmed)?;
    if success && let Some(error) = response::present(data, "error_message")? {
        valid(error.with_text(str::is_empty)?)?;
    }
    if let Some(reason) = response::present(data, "reason")? {
        reason.with_text(|v| {
            text(v, 64)?;
            valid(!success || v == "unknown_workflow_run_reason")
        })??;
    }
    Ok(state)
}

pub(super) fn response(s: Subject<'_>, data: &Value, review: Option<Action<'_>>) -> Result<()> {
    response::entity(s, data, "workflow-runs", RUN)?;
    response::project(s, data)?;
    data.required(DEFINITION)?.with_text(id)??;
    data.required(VERSION)?.with_text(id)??;
    response::returned(s, data, DEFINITION)?;
    response::returned(s, data, "workflow_definition_name")?;
    let verbose = data.required("verbose")?.boolean()?;
    let trigger = data.required("trigger_type")?;
    trigger.with_text(|v| text(v, 64))??;
    if let Some(review) = review {
        let (source, expected) = match review {
            Action::Start {
                source, verbose, ..
            } => {
                equal(trigger, "manual")?;
                (source, verbose.unwrap_or(false))
            }
            Action::Pause(run) | Action::Resume(run) | Action::Terminate(run) => {
                (run.source, run.verbose)
            }
            _ => return Err(ContractError::Intent),
        };
        equal(data.required(DEFINITION)?, source.definition.as_str())?;
        equal(data.required(VERSION)?, source.version.as_str())?;
        scope(verbose == expected)?;
    }
    dates(s, data)?;
    filter(s, "statuses", data, "status")?;
    filter(s, "trigger_types", data, "trigger_type")?;
    environment::returned(s, data, true)?;
    if let Some(value) = response::present(data, "workflow_dsl")? {
        value.with_text(definitions::dsl)??;
    }
    let state = lifecycle(data)?;
    tasks::check(data, verbose, state)
}
