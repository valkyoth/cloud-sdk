use super::super::super::analytics::orchestrator::{
    Action, Overlap, Run, Schedule, Settings, Snapshot, State,
};
use super::*;
use crate::control::data_orchestrator::v1alpha2::api::*;
mod failures;
mod tasks;

const BASE: &str = "/data-orchestrator/v1alpha2/regions/fr-par";
const DSL: &str = "version: 1.0.3\nname: batch\n";
const YAML: &str = r#"version: 1.0.3\nname: batch\n"#;
const SCHEDULE: Schedule<'_> = Schedule {
    expression: "0 6 * * 1-5",
    timezone: "Europe/Paris",
    overlap: Overlap::Forbid,
};
const CRON: &str =
    r#"{"schedule":"0 6 * * 1-5","timezone_identifier":"Europe/Paris","overlap":"forbid"}"#;
const END: &str = "2026-03-03T02:00:00Z";

fn source() -> Snapshot<'static> {
    Snapshot {
        definition: rid(ITEM),
        version: rid(OTHER),
    }
}

fn prior(state: State) -> Run<'static> {
    Run {
        id: rid(LINK),
        source: source(),
        state,
        verbose: false,
    }
}

fn version() -> String {
    format!(r#"{{"id":"{OTHER}","name":"v01","workflow_dsl":"{YAML}","is_current":true}}"#)
}
fn definition() -> String {
    format!(
        r#"{{"id":"{ITEM}","project_id":"{PROJECT}","name":"batch","region":"fr-par","srn":"srn://data-orchestrator.scw.eu/regions/fr-par/workflow-definitions/{ITEM}","workflow_timeout":"120s","environment_variables":{{"MODE":"sales"}},"cron_schedule":{CRON},"versions":[{}]}}"#,
        version()
    )
}
fn run(state: &str) -> String {
    format!(
        r#"{{"id":"{LINK}","project_id":"{PROJECT}","workflow_definition_id":"{ITEM}","workflow_version_id":"{OTHER}","workflow_definition_name":"batch","trigger_type":"manual","verbose":false,"created_at":"2026-03-02T01:00:00Z","region":"fr-par","status":"{state}"}}"#
    )
}

fn create() -> Change<'static> {
    Change::Workflow(Action::Create {
        name: "batch",
        version: "v01",
        dsl: DSL,
        settings: Settings {
            timeout: Some("120s"),
            schedule: Some(SCHEDULE),
            variables: Some(&["MODE"]),
        },
    })
}

#[test]
fn exact_initial_version_and_recurring_work() -> Result<()> {
    let version = CreateWorkflowDefinitionRequestWorkflowVersionConfig::object()?
        .with(
            CreateWorkflowDefinitionRequestWorkflowVersionConfig::NAME,
            "v01",
        )?
        .with(
            CreateWorkflowDefinitionRequestWorkflowVersionConfig::WORKFLOW_DSL,
            DSL,
        )?;
    let cron = CreateWorkflowDefinitionRequestCronScheduleConfig::object()?
        .with(
            CreateWorkflowDefinitionRequestCronScheduleConfig::SCHEDULE,
            SCHEDULE.expression,
        )?
        .with(
            CreateWorkflowDefinitionRequestCronScheduleConfig::TIMEZONE_IDENTIFIER,
            SCHEDULE.timezone,
        )?
        .with(
            CreateWorkflowDefinitionRequestCronScheduleConfig::OVERLAP,
            "forbid",
        )?;
    let request = CreateWorkflowDefinition::request("batch", PROJECT, "120s", &version)?
        .with(
            CreateWorkflowDefinition::ENVIRONMENT_VARIABLES,
            &[("MODE", "sales")],
        )?
        .with(CreateWorkflowDefinition::CRON_SCHEDULE, &cron)?;
    let body = format!(
        r#"{{"name":"batch","project_id":"{PROJECT}","environment_variables":{{"MODE":"sales"}},"workflow_timeout":"120s","cron_schedule":{CRON},"workflow_version":{{"name":"v01","workflow_dsl":"{YAML}"}}}}"#
    );
    assert!(!format!("{request:?}").contains("sales"));
    let _ = review(&create()).exchange(
        request,
        Method::Post,
        &format!("{BASE}/workflow-definitions"),
        Some(&body),
        &definition(),
    );
    Ok(())
}

#[test]
fn list_get_edit_version_and_definition_then_remove() -> Result<()> {
    let base = format!("{BASE}/workflow-definitions");
    let path = format!("{base}/{ITEM}");
    let out = definition();
    let list = read().exchange(
        ListWorkflowDefinitions::request()?
            .with(ListWorkflowDefinitions::PROJECT_ID, PROJECT)?
            .with(ListWorkflowDefinitions::PAGE_SIZE, 2)?,
        Method::Get,
        &format!("{base}?page_size=2&project_id={PROJECT}"),
        None,
        &page("workflow_definitions", &out),
    );
    assert_eq!(list.page().and_then(Page::total), Some(1));
    let _ = read().exchange(
        GetWorkflowDefinition::request(ITEM)?,
        Method::Get,
        &path,
        None,
        &out,
    );
    let next = Schedule {
        expression: "0 7 * * 1-5",
        overlap: Overlap::BufferOne,
        ..SCHEDULE
    };
    let schedule = UpdateWorkflowDefinitionRequestCronScheduleConfig::object()?
        .with(
            UpdateWorkflowDefinitionRequestCronScheduleConfig::SCHEDULE,
            next.expression,
        )?
        .with(
            UpdateWorkflowDefinitionRequestCronScheduleConfig::TIMEZONE_IDENTIFIER,
            next.timezone,
        )?
        .with(
            UpdateWorkflowDefinitionRequestCronScheduleConfig::OVERLAP,
            "buffer_one",
        )?;
    let request = UpdateWorkflowDefinition::request(ITEM)?
        .with(UpdateWorkflowDefinition::CRON_SCHEDULE, &schedule)?;
    let choice = Change::Workflow(Action::Update(
        source(),
        Settings {
            schedule: Some(next),
            ..Settings::default()
        },
    ));
    let new_cron = CRON
        .replace(SCHEDULE.expression, next.expression)
        .replace("forbid", "buffer_one");
    let _ = review(&choice).exchange(
        request,
        Method::Patch,
        &path,
        Some(&format!(r#"{{"cron_schedule":{new_cron}}}"#)),
        &out.replace(CRON, &new_cron),
    );
    let dsl = "version: 1.0.3\nname: later\n";
    let edit = Change::Workflow(Action::EditVersion {
        source: source(),
        current: true,
        dsl: Some(dsl),
    });
    let _ = review(&edit).exchange(
        UpdateWorkflowVersion::request(OTHER)?.with(UpdateWorkflowVersion::WORKFLOW_DSL, dsl)?,
        Method::Patch,
        &format!("{BASE}/workflow-versions/{OTHER}"),
        Some(r#"{"workflow_dsl":"version: 1.0.3\nname: later\n"}"#),
        &version().replace("batch", "later"),
    );
    let _ = review(&Change::Workflow(Action::DeleteDefinition(rid(ITEM)))).exchange(
        DeleteWorkflowDefinition::request(ITEM)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn manually_started_run_may_pause_resume_terminate_and_be_removed() -> Result<()> {
    let base = format!("{BASE}/workflow-runs");
    let path = format!("{base}/{LINK}");
    let choice = Change::Workflow(Action::Start {
        source: source(),
        verbose: None,
        variables: None,
    });
    let started = review(&choice).exchange(
        StartWorkflowDefinition::request(ITEM)?,
        Method::Post,
        &format!("{BASE}/workflow-definitions/{ITEM}/start"),
        Some("{}"),
        &run("running"),
    );
    let state = started.data()?.workflow_state()?;
    assert_eq!(state, State::Running);
    let filter = ListWorkflowRuns::request()?
        .with(ListWorkflowRuns::PAGE_SIZE, 2)?
        .with(ListWorkflowRuns::WORKFLOW_DEFINITION_ID, ITEM)?
        .with(ListWorkflowRuns::STATUSES, &["queued", "running"])?
        .with(ListWorkflowRuns::CREATED_AFTER, "2026-03-01T00:00:00Z")?
        .with(ListWorkflowRuns::TRIGGER_TYPES, &["manual"])?
        .with(ListWorkflowRuns::PROJECT_ID, PROJECT)?;
    let path_query = format!(
        "{base}?page_size=2&workflow_definition_id={ITEM}&statuses=queued&statuses=running\
         &created_after=2026-03-01T00%3A00%3A00Z&trigger_types=manual&project_id={PROJECT}"
    );
    let _ = read().exchange(
        filter,
        Method::Get,
        &path_query,
        None,
        &page("workflow_runs", &run("running")),
    );
    let paused = review(&Change::Workflow(Action::Pause(prior(state)))).exchange(
        PauseWorkflowRun::request(LINK)?,
        Method::Post,
        &format!("{path}/pause"),
        Some("{}"),
        &run("pausing"),
    );
    assert_eq!(paused.data()?.workflow_state()?, State::Pausing);
    let confirmed = read().exchange(
        GetWorkflowRun::request(LINK)?,
        Method::Get,
        &path,
        None,
        &run("paused"),
    );
    let resume = Change::Workflow(Action::Resume(prior(confirmed.data()?.workflow_state()?)));
    let _ = review(&resume).exchange(
        ResumeWorkflowRun::request(LINK)?,
        Method::Post,
        &format!("{path}/resume"),
        Some("{}"),
        &run("running"),
    );
    let stopping = review(&Change::Workflow(Action::Terminate(prior(State::Running)))).exchange(
        TerminateWorkflowRun::request(LINK)?,
        Method::Post,
        &format!("{path}/terminate"),
        Some("{}"),
        &run("interrupting"),
    );
    assert!(!stopping.data()?.workflow_state()?.terminal());
    let done = run("interrupted").replace(
        r#""status""#,
        &format!(r#""terminated_at":"{END}","reason":"cancellation","status""#),
    );
    let result = read().exchange(
        GetWorkflowRun::request(LINK)?,
        Method::Get,
        &path,
        None,
        &done,
    );
    let final_state = result.data()?.workflow_state()?;
    assert_eq!(final_state, State::Interrupted);
    let _ = review(&Change::Workflow(Action::DeleteRun(prior(final_state)))).exchange(
        DeleteWorkflowRun::request(LINK)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}
