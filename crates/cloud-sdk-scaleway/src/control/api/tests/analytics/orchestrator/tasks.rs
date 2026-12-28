use super::*;

fn task(details: &str) -> String {
    format!(
        r#"{{"id":"{NETWORK}","task_name":"derive","status":"succeeded","run_iteration":0,"terminated_at":"{END}","duration":"1s",{details}}}"#
    )
}
fn finished(tasks: &str) -> String {
    run("succeeded").replace(
        r#""status""#,
        &format!(r#""terminated_at":"{END}","task_runs":[{tasks}],"status""#),
    )
}

#[test]
fn verbose_inputs_require_explicit_disclosure_and_redacted_observation() -> Result<()> {
    let request = StartWorkflowDefinition::request(ITEM)?
        .with(StartWorkflowDefinition::VERBOSE, true)?
        .with(
            StartWorkflowDefinition::ENVIRONMENT_VARIABLES,
            &[("MODE", "fixture")],
        )?;
    let choice = Change::Workflow(Action::Start {
        source: source(),
        verbose: Some(true),
        variables: Some(&["MODE"]),
    });
    let details = r#""input":"{\"name\":\"inert\"}","set_task_run_details":{}"#;
    let out = finished(&task(details)).replace(
        r#""verbose":false"#,
        r#""verbose":true,"environment_variables":{"MODE":"fixture"}"#,
    );
    let response = review(&choice).exchange(
        request,
        Method::Post,
        &format!("{BASE}/workflow-definitions/{ITEM}/start"),
        Some(r#"{"environment_variables":{"MODE":"fixture"},"verbose":true}"#),
        &out,
    );
    let result = response.data()?;
    assert_eq!(result.workflow_state()?, State::Succeeded);
    let tasks = result.get(WorkflowRun::TASK_RUNS)?.required()?;
    let first = tasks.iter().next().ok_or(ContractError::Missing)??;
    let input = first.get(TaskRun::INPUT)?.required()?;
    assert!(!format!("{input:?}").contains("inert"));
    let get = GetWorkflowRun::request(LINK)?;
    invalid(
        read(),
        &get,
        &out.replace("true", "false"),
        ContractError::Value,
    );
    invalid(
        read(),
        &get,
        &out.replace(r#"{\"name\":\"inert\"}"#, "not JSON"),
        ContractError::Value,
    );
    Ok(())
}

#[test]
fn task_kinds_are_diagnostics_not_follow_on_calls() -> Result<()> {
    let job = format!(
        r#""serverless_job_task_run_details":{{"job_definition_id":"{ITEM}","job_run_id":"{OTHER}","exit_code":0}}"#
    );
    let container = format!(
        r#""run_serverless_container_task_run_details":{{"container_id":"{OTHER}","action":"deploy","status":"ready","image_url":"rg.fr-par.scw.cloud/sample/runner:v3"}}"#
    );
    let path = format!("{BASE}/workflow-runs/{LINK}");
    for detail in [
        &job,
        &container,
        r#""raise_task_run_details":{}"#,
        r#""set_task_run_details":{}"#,
        r#""wait_task_run_details":{}"#,
        r#""call_http_task_run_details":{}"#,
        r#""serverless_function_task_run_details":{}"#,
        r#""call_serverless_container_task_run_details":{}"#,
        r#""object_storage_task_run_details":{"action":"put"}"#,
        r#""generative_api_task_run_details":{}"#,
    ] {
        let body = finished(&task(detail));
        let reply = read().exchange(
            GetWorkflowRun::request(LINK)?,
            Method::Get,
            &path,
            None,
            &body,
        );
        assert!(reply.data()?.workflow_state()?.terminal());
    }
    let get = GetWorkflowRun::request(LINK)?;
    for bad in [
        job.replace("exit_code\":0", "exit_code\":23"),
        job.replace(OTHER, "invalid"),
        container.replace("rg.fr-par", "user@rg.fr-par"),
        String::from(r#""object_storage_task_run_details":{"access_key":"inert"}"#),
    ] {
        invalid(read(), &get, &finished(&task(&bad)), ContractError::Value);
    }
    let duplicate = task(&job);
    invalid(
        read(),
        &get,
        &finished(&format!("{duplicate},{duplicate}")),
        ContractError::Duplicate,
    );
    invalid(
        read(),
        &get,
        &finished(&format!("{duplicate},{}", duplicate.replace(NETWORK, ORG))),
        ContractError::Duplicate,
    );
    invalid(
        read(),
        &get,
        &finished(&task(
            r#""wait_task_run_details":{},"call_http_task_run_details":{}"#,
        )),
        ContractError::Combination,
    );
    Ok(())
}

#[test]
fn bounded_diagnostics_and_unknown_outcomes() -> Result<()> {
    let get = GetWorkflowRun::request(LINK)?;
    let attach =
        |field: &str| run("running").replace(r#""status""#, &format!(r#"{field},"status""#));
    for (field, size) in [("output", 32_769), ("error_message", 4097)] {
        let data = attach(&format!(r#""{field}":"{}""#, "a".repeat(size)));
        invalid(read(), &get, &data, ContractError::Limit);
    }
    for body in [
        attach(r#""terminated_at":"2026-03-03T02:00:00Z""#),
        attach(r#""duration":"-1s""#),
        attach(r#""error_message":"failed""#).replace("running", "succeeded"),
        attach(r#""reason":"timeout""#).replace("running", "succeeded"),
        finished("").replace(r#""task_runs""#, r#""reason":"timeout","task_runs""#),
        finished("").replace(r#""task_runs""#, r#""error_message":"failed","task_runs""#),
    ] {
        invalid(read(), &get, &body, ContractError::Value);
    }
    for state in ["succeeded", "interrupted", "future_status"] {
        let path = format!("{BASE}/workflow-runs/{LINK}");
        let result = read().exchange(
            GetWorkflowRun::request(LINK)?,
            Method::Get,
            &path,
            None,
            &run(state),
        );
        assert_eq!(result.data()?.workflow_state()?, State::Unconfirmed);
    }
    Ok(())
}
