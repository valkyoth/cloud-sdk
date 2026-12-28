use super::*;
use crate::control::serverless_jobs::v1alpha1::api::*;

const BASE: &str = "/serverless-jobs/v1alpha1/regions/fr-par";

fn change<'a>(item: &'a Change<'a>) -> Case<'a> {
    review(Track::JobsAlpha1, item)
}

#[test]
fn definition_with_embedded_schedule_and_legacy_command() -> Result<()> {
    let base = format!("{BASE}/job-definitions");
    let path = format!("{base}/{WORK}");
    let out = definition().replace(
        r#""region""#,
        &format!(r#""command":"run","cron_schedule":{CRON},"region""#),
    );
    let schedule = CreateJobDefinitionRequestCronScheduleConfig::object()?
        .with(
            CreateJobDefinitionRequestCronScheduleConfig::SCHEDULE,
            SCHEDULE.expression,
        )?
        .with(
            CreateJobDefinitionRequestCronScheduleConfig::TIMEZONE,
            SCHEDULE.timezone,
        )?;
    let policy = JobPolicy {
        schedule: Some(SCHEDULE),
        ..policy()
    };
    let request = CreateJobDefinition::request("runner", 1000, 2048, IMAGE, PROJECT, "600s")?
        .with(CreateJobDefinition::LOCAL_STORAGE_CAPACITY, 4096)?
        .with(CreateJobDefinition::COMMAND, "run")?
        .with(CreateJobDefinition::CRON_SCHEDULE, &schedule)?;
    let _=change(&Change::Job(JobChange::Create("runner",&policy))).exchange(request,
        Method::Post,&base,Some(&format!(r#"{{"name":"runner","cpu_limit":1000,"memory_limit":2048,"local_storage_capacity":4096,"image_uri":"{IMAGE}","command":"run","project_id":"{PROJECT}","job_timeout":"600s","cron_schedule":{CRON}}}"#)),&out);
    let list = read().exchange(
        ListJobDefinitions::request()?
            .with(ListJobDefinitions::PROJECT_ID, PROJECT)?
            .with(ListJobDefinitions::PAGE_SIZE, 2)?,
        Method::Get,
        &format!("{base}?page_size=2&project_id={PROJECT}"),
        None,
        &page("job_definitions", &out),
    );
    assert_eq!(list.page().and_then(Page::total), Some(1));
    let _ = read().exchange(
        GetJobDefinition::request(WORK)?,
        Method::Get,
        &path,
        None,
        &out,
    );
    let updated = JobPolicy {
        timeout: Some("90s"),
        ..JobPolicy::default()
    };
    let _ = change(&Change::Job(JobChange::Update(rid(WORK), &updated))).exchange(
        UpdateJobDefinition::request(WORK)?.with(UpdateJobDefinition::JOB_TIMEOUT, "90s")?,
        Method::Patch,
        &path,
        Some(r#"{"job_timeout":"90s"}"#),
        &out.replace("600s", "90s"),
    );
    let _ = change(&Change::Job(JobChange::Delete(rid(WORK)))).exchange(
        DeleteJobDefinition::request(WORK)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn alpha1_run_identity_repeated_filters_and_cancellation() -> Result<()> {
    let path = format!("{BASE}/job-runs/{OTHER}");
    let out = run("scheduled");
    let started = change(&start(1, 0)).exchange(
        StartJobDefinition::request(WORK, 1)?.with(StartJobDefinition::COMMAND, "run")?,
        Method::Post,
        &format!("{BASE}/job-definitions/{WORK}/start"),
        Some(r#"{"command":"run","replicas":1}"#),
        &format!(
            r#"{{"job_runs":[{}]}}"#,
            out.replace(r#""region""#, r#""command":"run","region""#)
        ),
    );
    let runs = started
        .data()?
        .get(StartJobDefinitionResponse::JOB_RUNS)?
        .required()?;
    assert_eq!(runs.len(), 1);
    let list = read().exchange(
        ListJobRuns::request()?
            .with(ListJobRuns::JOB_DEFINITION_ID, WORK)?
            .with(ListJobRuns::STATES, &["queued", "scheduled"])?,
        Method::Get,
        &format!("{BASE}/job-runs?job_definition_id={WORK}&states=queued&states=scheduled"),
        None,
        &page("job_runs", &out),
    );
    assert_eq!(list.page().map(Page::count), Some(1));
    let current = read().exchange(GetJobRun::request(OTHER)?, Method::Get, &path, None, &out);
    let state = current.data()?.run_state()?;
    assert_eq!(state, RunState::Scheduled);
    let stopped = change(&stop(state)).exchange(
        StopJobRun::request(OTHER)?,
        Method::Post,
        &format!("{path}/stop"),
        Some("{}"),
        &ended("canceled", r#""run_duration":"0s""#),
    );
    assert_eq!(stopped.data()?.run_outcome()?, RunOutcome::Canceled);
    Ok(())
}

#[test]
fn secret_references_under_the_definition() -> Result<()> {
    let base = format!("{BASE}/job-definitions/{WORK}/secrets");
    let path = format!("{base}/{LINK}");
    let reference = attachment();
    let secret_cfg = CreateJobDefinitionSecretsRequestSecretConfig::object()?
        .with(
            CreateJobDefinitionSecretsRequestSecretConfig::SECRET_MANAGER_ID,
            NS,
        )?
        .with(
            CreateJobDefinitionSecretsRequestSecretConfig::SECRET_MANAGER_VERSION,
            "2",
        )?
        .with(
            CreateJobDefinitionSecretsRequestSecretConfig::ENV_VAR_NAME,
            "REFERENCE",
        )?;
    let _=change(&Change::Job(JobChange::Attach(rid(WORK),&[secret("2")]))).exchange(
        CreateJobDefinitionSecrets::request(WORK,&[&secret_cfg])?,Method::Post,&base,
        Some(&format!(r#"{{"secrets":[{{"secret_manager_id":"{NS}","secret_manager_version":"2","env_var_name":"REFERENCE"}}]}}"#)),
        &format!(r#"{{"secrets":[{reference}]}}"#));
    let list = read().exchange(
        ListJobDefinitionSecrets::request(WORK)?,
        Method::Get,
        &base,
        None,
        &page("secrets", &reference),
    );
    assert!(list.page().is_none());
    let _ = read().exchange(
        GetJobDefinitionSecret::request(WORK, LINK)?,
        Method::Get,
        &path,
        None,
        &reference,
    );
    let _ = change(&Change::Job(JobChange::UpdateSecret(
        rid(WORK),
        rid(LINK),
        secret("3"),
    )))
    .exchange(
        UpdateJobDefinitionSecret::request(WORK, LINK)?
            .with(UpdateJobDefinitionSecret::SECRET_MANAGER_VERSION, "3")?,
        Method::Patch,
        &path,
        Some(r#"{"secret_manager_version":"3"}"#),
        &reference.replace(r#""2""#, r#""3""#),
    );
    let _ = change(&Change::Job(JobChange::Detach(rid(WORK), rid(LINK)))).exchange(
        DeleteJobDefinitionSecret::request(WORK, LINK)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}
