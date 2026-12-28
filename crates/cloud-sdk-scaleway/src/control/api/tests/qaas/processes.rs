use super::*;

pub(super) fn proof<'a>(request: &'a Record<'a, q::CreateProcess>) -> QaasReview<'a> {
    review(request, QaasChange::CreateProcess)
        .evidence(QaasEvidence::Compatibility {
            application: id(APP),
            platform: id(PLATFORM),
        })
        .state("available")
        .capacity(id(PLATFORM), COUNTS, LIMITS)
        .priced(price())
}

#[test]
fn process_binds_checked_catalog_pair_and_project() -> Result<()> {
    let build = || {
        q::CreateProcess::request(PROJECT, PLATFORM, APP, "demo")?
            .with(q::CreateProcess::INPUT, SETTINGS)?
            .with(q::CreateProcess::TAGS, &["one"])
    };
    let _ = run(
        &proof(&build()?),
        build()?,
        Method::Post,
        "processes",
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","platform_id":"{PLATFORM}","application_id":"{APP}","name":"demo","input":"{{\"fixture\":true}}","tags":["one"]}}"#
        )),
        &plus(
            &process("starting"),
            r#""input":"{\"fixture\":true}","progress":0"#,
        ),
    );
    let observed = plus(
        &process("completed"),
        &format!(r#""progress":1,"started_at":"{START}","finished_at":"{END}""#),
    );
    let _ = read(
        q::GetProcess::request(PROCESS)?,
        &format!("processes/{PROCESS}"),
        &observed,
    );
    let _ = read(
        q::ListProcesses::request(PROJECT)?
            .with(q::ListProcesses::APPLICATION_ID, APP)?
            .with(q::ListProcesses::TAGS, &["one"])?
            .with(q::ListProcesses::PAGE, 1)?
            .with(q::ListProcesses::PAGE_SIZE, 10)?
            .with(q::ListProcesses::ORDER_BY, "started_at_desc")?,
        &format!(
            "processes?application_id={APP}&tags=one&page=1&page_size=10&order_by=started_at_desc&project_id={PROJECT}"
        ),
        &page("processes", &observed),
    );
    let list = || {
        q::ListProcessResults::request(PROCESS)?
            .with(q::ListProcessResults::PAGE, 1)?
            .with(q::ListProcessResults::PAGE_SIZE, 5)?
            .with(q::ListProcessResults::ORDER_BY, "created_at_asc")
    };
    let _ = run(
        &review(&list()?, QaasChange::Inspect).evidence(process_ev()),
        list()?,
        Method::Get,
        &format!("processes/{PROCESS}/results?page=1&page_size=5&order_by=created_at_asc"),
        None,
        &page(
            "process_results",
            &format!(r#"{{"process_id":"{PROCESS}","result":"{{}}","created_at":"{END}"}}"#),
        ),
    );
    Ok(())
}

#[test]
fn process_edits_cancellation_and_purge_are_distinct_decisions() -> Result<()> {
    let path = format!("processes/{PROCESS}");
    let update = || {
        q::UpdateProcess::request(PROCESS)?
            .with(q::UpdateProcess::TAGS, &["one"])?
            .with(q::UpdateProcess::NAME, "demo")
    };
    let _ = run(
        &review(&update()?, QaasChange::UpdateProcess)
            .evidence(process_ev())
            .state("running"),
        update()?,
        Method::Patch,
        &path,
        Some(r#"{"name":"demo","tags":["one"]}"#),
        &process("running"),
    );
    let cancel = || q::CancelProcess::request(PROCESS);
    let _ = run(
        &review(&cancel()?, QaasChange::CancelProcess)
            .evidence(process_ev())
            .state("running"),
        cancel()?,
        Method::Post,
        &format!("{path}/cancel"),
        Some("{}"),
        &process("cancelled"),
    );
    let delete = || q::DeleteProcess::request(PROCESS);
    let _ = run(
        &review(&delete()?, QaasChange::DeleteProcess)
            .evidence(process_ev())
            .state("completed")
            .include_dependents(),
        delete()?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}
