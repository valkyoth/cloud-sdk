use super::*;
use crate::control::serverless_jobs::{v1alpha1::api as first, v1alpha2::api::*};

fn change<'a>(item: &'a Change<'a>) -> Case<'a> {
    review(Track::JobsAlpha2, item)
}

#[test]
fn no_cross_version_project_or_approval_reuse() -> Result<()> {
    let request = StartJobDefinition::request(WORK, 1)?;
    let choice = start(1, 0);
    let account = ok(ProjectId::new(PROJECT));
    read().rejects(&request, ContractError::Intent);
    review(Track::JobsAlpha1, &choice).rejects(&request, ContractError::Intent);
    change(&choice).rejects(
        &first::StartJobDefinition::request(WORK, 1)?,
        ContractError::Intent,
    );
    change(&choice).rejects(&StartJobDefinition::request(NS, 1)?, ContractError::Intent);
    change(&choice).rejects(
        &StartJobDefinition::request(WORK, 2)?,
        ContractError::Intent,
    );
    let previous = change(&choice);
    let replaced = Case {
        intent: previous.intent.accept_contract(),
        ..previous
    };
    replaced.rejects(&request, ContractError::Intent);
    for (project, region) in [
        (ok(ProjectId::new(NS)), Region::FrPar),
        (account, Region::NlAms),
    ] {
        let crossed = Case {
            intent: read()
                .intent
                .serverless(project, region, Track::JobsAlpha2, &choice),
            ..read()
        };
        crossed.rejects(&request, ContractError::Scope);
    }
    let no_opt_in = Case {
        intent: Intent::default(),
        ..read()
    };
    no_opt_in.rejects(&GetJobRun::request(OTHER)?, ContractError::Intent);
    no_opt_in.rejects(&GetSecret::request(LINK)?, ContractError::Intent);
    read().rejects(&ListJobDefinitions::request()?, ContractError::Missing);
    read().rejects(&ListJobRuns::request()?, ContractError::Missing);
    read().rejects(
        &ListJobRuns::request()?.with(ListJobRuns::PROJECT_ID, NS)?,
        ContractError::Scope,
    );
    read().rejects(
        &ListTriggers::request(WORK)?.with(ListTriggers::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    invalid(
        read(),
        &GetJobDefinition::request(WORK)?,
        &definition().replace(PROJECT, NS),
        ContractError::Scope,
    );
    invalid(
        read(),
        &GetJobRun::request(OTHER)?,
        &run("queued").replace(OTHER, LINK),
        ContractError::Scope,
    );
    Ok(())
}

#[test]
fn scheduled_cost_and_retry_bounds() -> Result<()> {
    for schedule in [
        "*/0 * * * *",
        "60 9 * * *",
        "1 2 3 4",
        "0 24 * * *",
        "@hourly",
        "0 1 * * 7-1",
    ] {
        let expected = Schedule {
            expression: schedule,
            ..SCHEDULE
        };
        let cfg = CreateTriggerRequestCronConfig::object(schedule, SCHEDULE.timezone)?;
        let evidence = Change::Job(JobChange::CreateTrigger(rid(WORK), "test", expected));
        change(&evidence).rejects(
            &CreateTrigger::request(WORK, "test", &cfg)?,
            ContractError::Value,
        );
    }
    let invalid_zone = Schedule {
        timezone: "Europe/../Paris",
        ..SCHEDULE
    };
    let config =
        CreateTriggerRequestCronConfig::object(SCHEDULE.expression, invalid_zone.timezone)?;
    let evidence = Change::Job(JobChange::CreateTrigger(rid(WORK), "test", invalid_zone));
    change(&evidence).rejects(
        &CreateTrigger::request(WORK, "test", &config)?,
        ContractError::Value,
    );
    for (replicas, retries, error) in [
        (0, 0, ContractError::Value),
        (51, 1, ContractError::Limit),
        (1, 11, ContractError::Value),
        (u32::MAX, 10, ContractError::Limit),
    ] {
        change(&start(replicas, retries))
            .rejects(&StartJobDefinition::request(WORK, replicas)?, error);
    }
    review(Track::JobsAlpha1, &start(1, 1)).rejects(
        &first::StartJobDefinition::request(WORK, 1)?,
        ContractError::Value,
    );
    let request = StartJobDefinition::request(WORK, 1)?
        .with(StartJobDefinition::COMMAND, "run")?
        .with(StartJobDefinition::STARTUP_COMMAND, &["run"])?;
    change(&start(1, 0)).rejects(&request, ContractError::Combination);
    let large = "x".repeat(4097);
    let args = [large.as_str()];
    change(&start(1, 0)).rejects(
        &StartJobDefinition::request(WORK, 1)?.with(StartJobDefinition::ARGS, &args)?,
        ContractError::Limit,
    );
    Ok(())
}

#[test]
fn ambiguous_start_and_stop_require_reconciliation() -> Result<()> {
    let request = StartJobDefinition::request(WORK, 2)?;
    let queued = run("queued");
    let other = queued.replace(OTHER, LINK);
    for (items, reason) in [
        (queued.clone(), ContractError::Scope),
        (format!("{queued},{queued}"), ContractError::Duplicate),
        (
            format!("{queued},{}", other.replace(WORK, NS)),
            ContractError::Scope,
        ),
        (
            format!(
                "{queued},{}",
                other.replace(r#""region""#, r#""attempts":2,"region""#)
            ),
            ContractError::Value,
        ),
    ] {
        invalid(
            change(&start(2, 0)),
            &request,
            &format!(r#"{{"job_runs":[{items}]}}"#),
            reason,
        );
    }
    let request = StopJobRun::request(OTHER)?;
    for state in [
        RunState::Unknown,
        RunState::Succeeded,
        RunState::Interrupted,
        RunState::Interrupting,
        RunState::Canceled,
        RunState::Failed,
        RunState::Scheduled,
        RunState::InternalError,
    ] {
        change(&stop(state)).rejects(&request, ContractError::Intent);
    }
    invalid(
        change(&stop(RunState::Running)),
        &request,
        &run("interrupting").replace(WORK, NS),
        ContractError::Scope,
    );
    // A race with normal completion does not turn a success into a cancellation.
    let response = change(&stop(RunState::Running)).exchange(
        request,
        Method::Post,
        &format!("/serverless-jobs/v1alpha2/regions/fr-par/job-runs/{OTHER}/stop"),
        Some("{}"),
        &ended("succeeded", r#""exit_code":0"#),
    );
    assert_eq!(response.data()?.run_outcome()?, RunOutcome::Succeeded);
    Ok(())
}

#[test]
fn contradictory_or_incomplete_terminal_evidence() -> Result<()> {
    let get = GetJobRun::request(OTHER)?;
    for body in [
        ended("running", r#""attempts":1"#),
        ended("succeeded", r#""exit_code":1"#),
        ended("succeeded", r#""exit_code":0,"error_message":"not ready""#),
        ended("succeeded", r#""exit_code":0,"reason":"timeout""#),
        ended("failed", r#""exit_code":0"#),
        ended(
            "failed",
            r#""exit_code":1,"started_at":"2027-01-01T00:00:00Z""#,
        ),
        ended("interrupted", r#""run_duration":"-1s""#),
        run("queued").replace(r#""region""#, r#""exit_code":9,"region""#),
        run("running").replace(r#""region""#, r#""secrets":{"value":"inert"},"region""#),
    ] {
        invalid(read(), &get, &body, ContractError::Value);
    }
    let path = format!("/serverless-jobs/v1alpha2/regions/fr-par/job-runs/{OTHER}");
    for body in [
        run("interrupted"),
        run("new_state"),
        ended("succeeded", r#""attempts":1"#),
    ] {
        let checked = read().exchange(GetJobRun::request(OTHER)?, Method::Get, &path, None, &body);
        assert_eq!(checked.data()?.run_outcome()?, RunOutcome::Unconfirmed);
    }
    Ok(())
}

#[test]
fn filter_scope_and_page_identity() -> Result<()> {
    let request = ListJobRuns::request()?.with(ListJobRuns::JOB_DEFINITION_ID, WORK)?;
    let filtered = request.with(ListJobRuns::STATES, &["queued"])?;
    invalid(
        read(),
        &filtered,
        &page("job_runs", &run("running")),
        ContractError::Scope,
    );
    let queued = run("queued");
    invalid(
        read(),
        &filtered,
        &page("job_runs", &queued.replace(WORK, NS)),
        ContractError::Scope,
    );
    invalid(
        read(),
        &filtered,
        &format!(r#"{{"job_runs":[{queued},{queued}],"total_count":2}}"#),
        ContractError::Duplicate,
    );
    read().rejects(
        &filtered.with(ListJobRuns::STATE, "queued")?,
        ContractError::Combination,
    );
    read().rejects(
        &ListJobRuns::request()?
            .with(ListJobRuns::PROJECT_ID, PROJECT)?
            .with(ListJobRuns::STATES, &["queued", "queued"])?,
        ContractError::Duplicate,
    );
    read().rejects(
        &ListJobRuns::request()?
            .with(ListJobRuns::PROJECT_ID, PROJECT)?
            .with(ListJobRuns::REASONS, &["unknown_reason"])?,
        ContractError::Value,
    );
    Ok(())
}

#[test]
fn secret_references_cannot_broaden_access_or_return_contents() -> Result<()> {
    let item = CreateSecretsRequestSecretConfig::object()?
        .with(CreateSecretsRequestSecretConfig::SECRET_MANAGER_ID, NS)?
        .with(
            CreateSecretsRequestSecretConfig::SECRET_MANAGER_VERSION,
            "2",
        )?
        .with(CreateSecretsRequestSecretConfig::ENV_VAR_NAME, "REFERENCE")?;
    let expected = [secret("2")];
    let refs = [&item];
    let evidence = Change::Job(JobChange::Attach(rid(WORK), &expected));
    let request = CreateSecrets::request(WORK, &refs)?;
    let value = second_attachment();
    invalid(
        change(&evidence),
        &request,
        r#"{"secrets":[]}"#,
        ContractError::Scope,
    );
    for other in [
        value.replace(NS, OTHER),
        value.replace(WORK, OTHER),
        value.replace("REFERENCE", "OTHER"),
    ] {
        invalid(
            change(&evidence),
            &request,
            &format!(r#"{{"secrets":[{other}]}}"#),
            ContractError::Scope,
        );
    }
    let duplicate = [secret("2"), secret("2")];
    change(&Change::Job(JobChange::Attach(rid(WORK), &duplicate))).rejects(
        &CreateSecrets::request(WORK, &[&item, &item])?,
        ContractError::Duplicate,
    );
    for body in [
        value.replace(r#""name""#, r#""value":"inert","name""#),
        value.replace(r#""region""#, r#""payload":"inert","region""#),
        value.replace(r#""2""#, r#""latest""#),
    ] {
        invalid(
            read(),
            &GetSecret::request(LINK)?,
            &body,
            ContractError::Value,
        );
    }
    invalid(
        read(),
        &ListSecrets::request(WORK)?,
        &format!(r#"{{"secrets":[{value}],"total_count":2}}"#),
        ContractError::Value,
    );
    let review = Change::Job(JobChange::UpdateSecret(rid(WORK), rid(LINK), secret("3")));
    let patch = UpdateSecret::request(LINK)?.with(UpdateSecret::SECRET_MANAGER_VERSION, "3")?;
    invalid(change(&review), &patch, &value, ContractError::Scope);
    change(&review).rejects(
        &UpdateSecret::request(OTHER)?.with(UpdateSecret::SECRET_MANAGER_VERSION, "3")?,
        ContractError::Intent,
    );
    change(&Change::Job(JobChange::UpdateSecret(
        rid(WORK),
        rid(LINK),
        secret("latest"),
    )))
    .rejects(
        &UpdateSecret::request(LINK)?.with(UpdateSecret::SECRET_MANAGER_VERSION, "latest")?,
        ContractError::Value,
    );
    for path in [
        "/",
        "/srv/../test",
        "/dev/null",
        "/run//sample",
        "/etc/config",
    ] {
        let mount = JobSecret {
            mount: Mount::File(path),
            ..secret("2")
        };
        let decision = Change::Job(JobChange::UpdateSecret(rid(WORK), rid(LINK), mount));
        change(&decision).rejects(
            &UpdateSecret::request(LINK)?.with(UpdateSecret::PATH, path)?,
            ContractError::Value,
        );
    }
    Ok(())
}

#[test]
fn resources_environment_and_schedule_replacement_are_explicit() -> Result<()> {
    for ttl in ["0s", "86401s", "-1s"] {
        let policy = JobPolicy {
            timeout: Some(ttl),
            ..JobPolicy::default()
        };
        change(&Change::Job(JobChange::Update(rid(WORK), &policy))).rejects(
            &UpdateJobDefinition::request(WORK)?.with(UpdateJobDefinition::JOB_TIMEOUT, ttl)?,
            ContractError::Value,
        );
    }
    for (field, policy) in [
        (
            UpdateJobDefinition::CPU_LIMIT,
            JobPolicy {
                cpu: Some(0),
                ..JobPolicy::default()
            },
        ),
        (
            UpdateJobDefinition::MEMORY_LIMIT,
            JobPolicy {
                memory: Some(0),
                ..JobPolicy::default()
            },
        ),
        (
            UpdateJobDefinition::LOCAL_STORAGE_CAPACITY,
            JobPolicy {
                storage: Some(0),
                ..JobPolicy::default()
            },
        ),
    ] {
        change(&Change::Job(JobChange::Update(rid(WORK), &policy))).rejects(
            &UpdateJobDefinition::request(WORK)?.with(field, 0)?,
            ContractError::Value,
        );
    }
    let variables = [("MODE", "fixture")];
    let patch = UpdateJobDefinition::request(WORK)?
        .with(UpdateJobDefinition::ENVIRONMENT_VARIABLES, &variables)?;
    change(&Change::Job(JobChange::Update(
        rid(WORK),
        &JobPolicy::default(),
    )))
    .rejects(&patch, ContractError::Intent);
    let policy = JobPolicy {
        variables: Some(&["MODE"]),
        ..JobPolicy::default()
    };
    let unexpected = definition().replace(
        r#""region""#,
        r#""environment_variables":{"MODE":"mismatch"},"region""#,
    );
    invalid(
        change(&Change::Job(JobChange::Update(rid(WORK), &policy))),
        &patch,
        &unexpected,
        ContractError::Scope,
    );
    let trigger = Change::Job(JobChange::UpdateTrigger(rid(LINK), rid(WORK), SCHEDULE));
    let rename = UpdateTrigger::request(LINK)?.with(UpdateTrigger::NAME, "later")?;
    let out = format!(
        r#"{{"id":"{LINK}","job_definition_id":"{WORK}","name":"later","cron_config":{CRON}}}"#
    );
    invalid(
        change(&trigger),
        &rename,
        &out.replace("Europe/Paris", "UTC"),
        ContractError::Scope,
    );
    invalid(
        change(&trigger),
        &rename,
        &out.replace(WORK, NS),
        ContractError::Scope,
    );
    Ok(())
}
