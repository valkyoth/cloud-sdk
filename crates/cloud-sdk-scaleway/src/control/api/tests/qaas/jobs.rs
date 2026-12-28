use super::*;

#[test]
fn job_creation_transports_exactly_one_opaque_variant() -> Result<()> {
    for (field, key) in [
        (q::JobCircuit::PERCEVAL_CIRCUIT, "perceval_circuit"),
        (q::JobCircuit::QISKIT_CIRCUIT, "qiskit_circuit"),
    ] {
        let circuit = q::JobCircuit::object()?.with(field, OPAQUE)?;
        let build = || {
            q::CreateJob::request("demo", SESSION, &circuit, "2.5s")?
                .with(q::CreateJob::TAGS, &["one", "two words"])?
                .with(q::CreateJob::MODEL_ID, MODEL)?
                .with(q::CreateJob::PARAMETERS, SETTINGS)
        };
        let wire = format!(
            r#"{{"name":"demo","tags":["one","two words"],"session_id":"{SESSION}","circuit":{{"{key}":"opaque-fixture"}},"max_duration":"2.5s","model_id":"{MODEL}","parameters":"{{\"fixture\":true}}"}}"#
        );
        let data = plus(
            &job("waiting"),
            &format!(r#""model_id":"{MODEL}","parameters":"{{\"fixture\":true}}""#),
        );
        let reply = run(
            &job_review(&build()?).model(id(MODEL)),
            build()?,
            Method::Post,
            "jobs",
            Some(&wire),
            &data,
        );
        assert!(
            reply
                .data()?
                .get(q::Job::ID)?
                .required()?
                .inspect(|s| s == JOB)?
        );
    }
    Ok(())
}

#[test]
fn job_and_result_reads_check_session_and_job() -> Result<()> {
    let get = || q::GetJob::request(JOB);
    let status = plus(
        &job("completed"),
        r#""job_duration":"2.500s","result_distribution":"{}""#,
    );
    let _ = run(
        &review(&get()?, QaasChange::Inspect).evidence(job_ev()),
        get()?,
        Method::Get,
        &format!("jobs/{JOB}"),
        None,
        &status,
    );
    let circuit = || q::GetJobCircuit::request(JOB);
    let _ = run(
        &review(&circuit()?, QaasChange::Inspect).evidence(job_ev()),
        circuit()?,
        Method::Get,
        &format!("jobs/{JOB}/circuit"),
        None,
        r#"{"qiskit_circuit":"opaque-fixture","perceval_circuit":null}"#,
    );
    let results = || {
        q::ListJobResults::request(JOB)?
            .with(q::ListJobResults::PAGE, 1)?
            .with(q::ListJobResults::PAGE_SIZE, 5)?
            .with(q::ListJobResults::ORDER_BY, "created_at_desc")
    };
    for data in [
        r#""result":"{}""#,
        r#""url":"https://storage.example.test/result""#,
    ] {
        let _ = run(
            &review(&results()?, QaasChange::Inspect).evidence(job_ev()),
            results()?,
            Method::Get,
            &format!("jobs/{JOB}/results?page=1&page_size=5&order_by=created_at_desc"),
            None,
            &page(
                "job_results",
                &format!(r#"{{"job_id":"{JOB}",{data},"created_at":"{END}"}}"#),
            ),
        );
    }
    Ok(())
}

#[test]
fn job_listing_has_two_noninterchangeable_scopes() -> Result<()> {
    let list = || {
        q::ListJobs::request()?
            .with(q::ListJobs::TAGS, &["one", "two words"])?
            .with(q::ListJobs::PAGE, 1)?
            .with(q::ListJobs::PAGE_SIZE, 10)?
            .with(q::ListJobs::ORDER_BY, "status_asc")?
            .with(q::ListJobs::SESSION_ID, SESSION)
    };
    let _ = run(
        &review(&list()?, QaasChange::Inspect).evidence(session_ev()),
        list()?,
        Method::Get,
        &format!(
            "jobs?tags=one&tags=two%20words&page=1&page_size=10&order_by=status_asc&session_id={SESSION}"
        ),
        None,
        &page("jobs", &job("running")),
    );
    let all = || q::ListJobs::request()?.with(q::ListJobs::PROJECT_ID, PROJECT);
    let _ = run(
        &review(&all()?, QaasChange::Inspect),
        all()?,
        Method::Get,
        &format!("jobs?project_id={PROJECT}"),
        None,
        &page("jobs", &job("completed")),
    );
    Ok(())
}

#[test]
fn job_metadata_cancel_and_terminal_delete() -> Result<()> {
    let path = format!("jobs/{JOB}");
    let update = || {
        q::UpdateJob::request(JOB)?
            .with(q::UpdateJob::NAME, "demo")?
            .with(q::UpdateJob::TAGS, &["one", "two words"])
    };
    let _ = run(
        &review(&update()?, QaasChange::UpdateJob)
            .evidence(job_ev())
            .state("running"),
        update()?,
        Method::Patch,
        &path,
        Some(r#"{"name":"demo","tags":["one","two words"]}"#),
        &job("running"),
    );
    let cancel = || q::CancelJob::request(JOB);
    let _ = run(
        &review(&cancel()?, QaasChange::CancelJob)
            .evidence(job_ev())
            .state("running"),
        cancel()?,
        Method::Post,
        &format!("{path}/cancel"),
        Some("{}"),
        &job("cancelling"),
    );
    let delete = || q::DeleteJob::request(JOB);
    let _ = run(
        &review(&delete()?, QaasChange::DeleteJob)
            .evidence(job_ev())
            .state("cancelled"),
        delete()?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}
