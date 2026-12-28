use super::*;
use crate::control::serverless_jobs::v1alpha2::api::*;

const BASE: &str = "/serverless-jobs/v1alpha2/regions/fr-par";

fn change<'a>(item: &'a Change<'a>) -> Case<'a> {
    review(Track::JobsAlpha2, item)
}

#[test]
fn explicit_storage_args_retry_policy_and_environment() -> Result<()> {
    let base = format!("{BASE}/job-definitions");
    let path = format!("{base}/{WORK}");
    let out=definition().replace(r#""region""#,r#""startup_command":["run"],"args":["reports"],"environment_variables":{"MODE":"test"},"retry_policy":{"max_retries":2},"region""#);
    let retry = RetryPolicyInput::object(2)?;
    let policy = JobPolicy {
        variables: Some(&["MODE"]),
        retries: Some(2),
        ..policy()
    };
    let request = CreateJobDefinition::request("runner", 1000, 2048, 4096, IMAGE, PROJECT, "600s")?
        .with(
            CreateJobDefinition::ENVIRONMENT_VARIABLES,
            &[("MODE", "test")],
        )?
        .with(CreateJobDefinition::ARGS, &["reports"])?
        .with(CreateJobDefinition::STARTUP_COMMAND, &["run"])?
        .with(CreateJobDefinition::RETRY_POLICY, &retry)?;
    let _=change(&Change::Job(JobChange::Create("runner",&policy))).exchange(request,
        Method::Post,&base,Some(&format!(r#"{{"name":"runner","cpu_limit":1000,"memory_limit":2048,"local_storage_capacity":4096,"image_uri":"{IMAGE}","startup_command":["run"],"args":["reports"],"project_id":"{PROJECT}","environment_variables":{{"MODE":"test"}},"job_timeout":"600s","retry_policy":{{"max_retries":2}}}}"#)),&out);
    let list = read().exchange(
        ListJobDefinitions::request()?
            .with(ListJobDefinitions::PROJECT_ID, PROJECT)?
            .with(ListJobDefinitions::PAGE, 1)?,
        Method::Get,
        &format!("{base}?page=1&project_id={PROJECT}"),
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
        retries: Some(0),
        ..JobPolicy::default()
    };
    let retry = UpdateJobDefinitionRequestUpdateRetryPolicy::object()?
        .with(UpdateJobDefinitionRequestUpdateRetryPolicy::MAX_RETRIES, 0)?;
    let _ = change(&Change::Job(JobChange::Update(rid(WORK), &updated))).exchange(
        UpdateJobDefinition::request(WORK)?.with(UpdateJobDefinition::RETRY_POLICY, &retry)?,
        Method::Patch,
        &path,
        Some(r#"{"retry_policy":{"max_retries":0}}"#),
        &out.replace("retries\":2", "retries\":0"),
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
fn repeat_execution_budget_and_pending_interruption() -> Result<()> {
    let path = format!("{BASE}/job-runs/{OTHER}");
    let out = run("queued").replace(r#""region""#, r#""attempts":0,"args":["reports"],"region""#);
    let second = out.replace(OTHER, LINK);
    let started = change(&start(2, 2)).exchange(
        StartJobDefinition::request(WORK, 2)?.with(StartJobDefinition::ARGS, &["reports"])?,
        Method::Post,
        &format!("{BASE}/job-definitions/{WORK}/start"),
        Some(r#"{"args":["reports"],"replicas":2}"#),
        &format!(r#"{{"job_runs":[{out},{second}]}}"#),
    );
    let runs = started
        .data()?
        .get(StartJobDefinitionResponse::JOB_RUNS)?
        .required()?;
    assert_eq!(runs.len(), 2);
    for item in runs.iter() {
        assert_eq!(item?.run_state()?, RunState::Queued);
    }
    let failed = ended(
        "failed",
        r#""reason":"exited_with_error","exit_code":1,"attempts":2"#,
    );
    let list=read().exchange(ListJobRuns::request()?.with(ListJobRuns::PROJECT_ID,PROJECT)?
        .with(ListJobRuns::STATES,&["failed"])?.with(ListJobRuns::REASONS,&["exited_with_error","timeout"])?,
        Method::Get,&format!("{BASE}/job-runs?project_id={PROJECT}&states=failed&reasons=exited_with_error&reasons=timeout"),
        None,&page("job_runs",&failed));
    for item in list
        .data()?
        .get(ListJobRunsResponse::JOB_RUNS)?
        .required()?
        .iter()
    {
        assert_eq!(item?.run_outcome()?, RunOutcome::Failed);
    }
    let current = read().exchange(
        GetJobRun::request(OTHER)?,
        Method::Get,
        &path,
        None,
        &run("running"),
    );
    let state = current.data()?.run_state()?;
    assert_eq!(state, RunState::Running);
    let stopped = change(&stop(state)).exchange(
        StopJobRun::request(OTHER)?,
        Method::Post,
        &format!("{path}/stop"),
        Some("{}"),
        &run("interrupting"),
    );
    assert_eq!(stopped.data()?.run_outcome()?, RunOutcome::Unconfirmed);
    let checked = read().exchange(
        GetJobRun::request(OTHER)?,
        Method::Get,
        &path,
        None,
        &ended("interrupted", r#""reason":"cancellation""#),
    );
    assert_eq!(checked.data()?.run_outcome()?, RunOutcome::Canceled);
    Ok(())
}

#[test]
fn separate_references_match_by_mount_not_by_array_position() -> Result<()> {
    let base = format!("{BASE}/secrets");
    let path = format!("{base}/{LINK}");
    let env = second_attachment();
    let file = env.replace(LINK, OTHER).replace(
        r#""env_var":{"name":"REFERENCE"}"#,
        r#""file":{"path":"/run/secrets/reference"}"#,
    );
    let variable = CreateSecretsRequestSecretConfig::object()?
        .with(CreateSecretsRequestSecretConfig::SECRET_MANAGER_ID, NS)?
        .with(
            CreateSecretsRequestSecretConfig::SECRET_MANAGER_VERSION,
            "2",
        )?
        .with(CreateSecretsRequestSecretConfig::ENV_VAR_NAME, "REFERENCE")?;
    let mounted = CreateSecretsRequestSecretConfig::object()?
        .with(CreateSecretsRequestSecretConfig::SECRET_MANAGER_ID, NS)?
        .with(
            CreateSecretsRequestSecretConfig::SECRET_MANAGER_VERSION,
            "2",
        )?
        .with(
            CreateSecretsRequestSecretConfig::PATH,
            "/run/secrets/reference",
        )?;
    let items = [
        secret("2"),
        JobSecret {
            mount: Mount::File("/run/secrets/reference"),
            ..secret("2")
        },
    ];
    let _=change(&Change::Job(JobChange::Attach(rid(WORK),&items))).exchange(
        CreateSecrets::request(WORK,&[&variable,&mounted])?,Method::Post,&base,
        Some(&format!(r#"{{"job_definition_id":"{WORK}","secrets":[{{"secret_manager_id":"{NS}","secret_manager_version":"2","env_var_name":"REFERENCE"}},{{"secret_manager_id":"{NS}","secret_manager_version":"2","path":"/run/secrets/reference"}}]}}"#)),
        &format!(r#"{{"secrets":[{file},{env}]}}"#));
    let list = read().exchange(
        ListSecrets::request(WORK)?,
        Method::Get,
        &format!("{base}?job_definition_id={WORK}"),
        None,
        &format!(r#"{{"secrets":[{file},{env}],"total_count":2}}"#),
    );
    assert!(list.page().is_none());
    let _ = read().exchange(GetSecret::request(LINK)?, Method::Get, &path, None, &env);
    let new = JobSecret {
        mount: Mount::Variable("REVISED"),
        ..secret("3")
    };
    let _ = change(&Change::Job(JobChange::UpdateSecret(
        rid(WORK),
        rid(LINK),
        new,
    )))
    .exchange(
        UpdateSecret::request(LINK)?
            .with(UpdateSecret::SECRET_MANAGER_VERSION, "3")?
            .with(UpdateSecret::ENV_VAR_NAME, "REVISED")?,
        Method::Patch,
        &path,
        Some(r#"{"secret_manager_version":"3","env_var_name":"REVISED"}"#),
        &env.replace(r#""2""#, r#""3""#)
            .replace("REFERENCE", "REVISED"),
    );
    let _ = change(&Change::Job(JobChange::Detach(rid(WORK), rid(LINK)))).exchange(
        DeleteSecret::request(LINK)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn independent_cron_trigger_with_argv() -> Result<()> {
    let base = format!("{BASE}/triggers");
    let path = format!("{base}/{LINK}");
    let cfg = CreateTriggerRequestCronConfig::object(SCHEDULE.expression, SCHEDULE.timezone)?
        .with(CreateTriggerRequestCronConfig::STARTUP_COMMAND, &["run"])?
        .with(CreateTriggerRequestCronConfig::ARGS, &["weekday"])?;
    let fields = format!(
        r#""job_definition_id":"{WORK}","name":"weekday","cron_config":{{"schedule":"0 6 * * 1-5","timezone":"Europe/Paris","startup_command":["run"],"args":["weekday"]}}"#
    );
    let out = format!(r#"{{"id":"{LINK}",{fields}}}"#);
    let _ = change(&Change::Job(JobChange::CreateTrigger(
        rid(WORK),
        "weekday",
        SCHEDULE,
    )))
    .exchange(
        CreateTrigger::request(WORK, "weekday", &cfg)?,
        Method::Post,
        &base,
        Some(&format!("{{{fields}}}")),
        &out,
    );
    let _ = read().exchange(GetTrigger::request(LINK)?, Method::Get, &path, None, &out);
    let list = read().exchange(
        ListTriggers::request(WORK)?.with(ListTriggers::PAGE_SIZE, 2)?,
        Method::Get,
        &format!("{base}?job_definition_id={WORK}&page_size=2"),
        None,
        &page("triggers", &out),
    );
    assert_eq!(list.page().and_then(Page::total), Some(1));
    let updated = Schedule {
        expression: "0 7 * * 1-5",
        ..SCHEDULE
    };
    let cfg = UpdateTriggerRequestCronConfig::object()?
        .with(UpdateTriggerRequestCronConfig::SCHEDULE, updated.expression)?
        .with(UpdateTriggerRequestCronConfig::TIMEZONE, updated.timezone)?;
    let _ = change(&Change::Job(JobChange::UpdateTrigger(
        rid(LINK),
        rid(WORK),
        updated,
    )))
    .exchange(
        UpdateTrigger::request(LINK)?.with(UpdateTrigger::CRON_CONFIG, &cfg)?,
        Method::Patch,
        &path,
        Some(r#"{"cron_config":{"schedule":"0 7 * * 1-5","timezone":"Europe/Paris"}}"#),
        &out.replace(SCHEDULE.expression, updated.expression),
    );
    let _ = change(&Change::Job(JobChange::DeleteTrigger(rid(LINK)))).exchange(
        DeleteTrigger::request(LINK)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}
