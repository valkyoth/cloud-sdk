//! Decode failures spend an attempt. Never equate them to a failed mutation.
use super::delivery::rejected;
use super::*;

#[test]
fn billable_reply_cannot_substitute_job_session_model_or_status() -> Result<()> {
    let input = q::JobCircuit::object()?.with(q::JobCircuit::QISKIT_CIRCUIT, OPAQUE)?;
    let req = q::CreateJob::request("demo", SESSION, &input, "2s")?;
    let proof = job_review(&req);
    for bad in [
        job("waiting").replace(SESSION, OTHER),
        job("running").replace(JOB, "malformed"),
        job("running").replace("demo", "other"),
        job("unknown_status"),
        plus(&job("waiting"), &format!(r#""started_at":"{START}""#)),
        plus(&job("running"), r#""job_duration":"1s""#),
        plus(&job("running"), r#""result_distribution":"opaque-fixture""#),
        plus(&job("completed"), r#""job_duration":"2.000000001s""#),
        plus(&job("waiting"), &format!(r#""model_id":"{MODEL}""#)),
        plus(
            &job("running"),
            &format!(r#""srn":"srn://quantum.scw.eu/jobs/{OTHER}""#),
        ),
        plus(&job("running"), r#""status":"completed""#),
        plus(
            &job("running"),
            r#""unexpected":{"payload":"opaque-fixture"}"#,
        ),
        String::from("non-json"),
        String::from("{}"),
    ] {
        rejected(&req, approved(&proof), &bad)?;
    }
    let read = q::GetJob::request(JOB)?;
    let check = review(&read, QaasChange::Inspect).evidence(job_ev());
    for bad in [
        job("running").replace(JOB, OTHER),
        plus(&job("running"), &format!(r#""job_id":"{OTHER}""#)),
        job("running").replace(SESSION, OTHER),
    ] {
        rejected(&read, approved(&check), &bad)?;
    }
    Ok(())
}

#[test]
fn result_and_circuit_limits_are_enforced_after_json_decoding() -> Result<()> {
    let query = q::ListJobResults::request(JOB)?;
    let proof = review(&query, QaasChange::Inspect).evidence(job_ev());
    let item = |field: &str| format!(r#"{{"job_id":"{JOB}",{field}}}"#);
    for bad in [
        item(r#""url":"http://storage.example.test/result""#),
        item(r#""url":"https://other@storage.example.test/result""#),
        item(r#""result":null,"url":null"#),
        item(r#""result":"""#),
        item(r#""result":"opaque-fixture""#).replace(JOB, OTHER),
        item(&format!(
            r#""session_id":"{OTHER}","result":"opaque-fixture""#
        )),
        item(&format!(r#""result":"{}""#, "a".repeat(256 * 1024 + 1))),
    ] {
        rejected(&query, approved(&proof), &page("job_results", &bad))?;
    }
    let a = item(&format!(r#""result":"{}""#, "a".repeat(256 * 1024)));
    let b = item(r#""result":"x""#);
    let oversize = format!(r#"{{"job_results":[{a},{a},{b}],"total_count":3}}"#);
    rejected(&query, approved(&proof), &oversize)?;
    let query = q::ListProcessResults::request(PROCESS)?;
    let proof = review(&query, QaasChange::Inspect).evidence(process_ev());
    for bad in [
        format!(r#"{{"process_id":"{OTHER}","result":"{{}}"}}"#),
        format!(r#"{{"process_id":"{PROCESS}","url":"https://storage.example.test/result"}}"#),
        format!(
            r#"{{"process_id":"{PROCESS}","result":"{{}}","url":"https://storage.example.test/result"}}"#
        ),
    ] {
        rejected(&query, approved(&proof), &page("process_results", &bad))?;
    }
    let query = q::GetJobCircuit::request(JOB)?;
    let proof = review(&query, QaasChange::Inspect).evidence(job_ev());
    for bad in [
        format!(r#"{{"job_id":"{OTHER}","qiskit_circuit":"opaque-fixture"}}"#),
        format!(r#"{{"session_id":"{OTHER}","qiskit_circuit":"opaque-fixture"}}"#),
        String::from("{}"),
        String::from(r#"{"perceval_circuit":null,"qiskit_circuit":null}"#),
        String::from(r#"{"perceval_circuit":"opaque-fixture","qiskit_circuit":"opaque-fixture"}"#),
        format!(r#"{{"qiskit_circuit":"{}"}}"#, "x".repeat(256 * 1024 + 1)),
    ] {
        rejected(&query, approved(&proof), &bad)?;
    }
    Ok(())
}

#[test]
fn project_platform_booking_and_duration_conflicts() -> Result<()> {
    let get = q::GetSession::request(SESSION)?;
    for bad in [
        session("running").replace(PROJECT, OTHER),
        session("running").replace(SESSION, OTHER),
        session("running").replace("10s", "31s"),
        session("running").replace("30s", "-1s"),
        plus(&session("stopped"), r#""waiting_job_count":"2""#),
        plus(&session("running"), &format!(r#""terminated_at":"{END}""#)),
        plus(&session("running"), r#""origin_type":"process""#),
        plus(
            &session("running"),
            &format!(r#""started_at":"{START}","created_at":"{END}""#),
        ),
    ] {
        rejected(&get, cx(), &bad)?;
    }
    let create = q::CreateSession::request(PROJECT, PLATFORM, "30s")?
        .with(q::CreateSession::DEDUPLICATION_ID, "once")?;
    let proof = sessions::proof(&create);
    let valid = plus(&session("starting"), r#""deduplication_id":"once""#);
    for bad in [
        valid.replace(PLATFORM, OTHER),
        valid.replace("30s", "31s"),
        valid.replace("once", "other"),
        plus(&valid, &format!(r#""booking_id":"{BOOKING}""#)),
    ] {
        rejected(&create, approved(&proof), &bad)?;
    }
    let query = q::GetBooking::request(BOOKING)?;
    let proof = review(&query, QaasChange::Inspect).evidence(QaasEvidence::Booking(id(BOOKING)));
    for bad in [
        slot("waiting").replace(BOOKING, OTHER),
        slot("waiting").replace(START, END),
        slot("waiting").replace("Europe/Paris", "a//b"),
    ] {
        rejected(&query, approved(&proof), &bad)?;
    }
    Ok(())
}

#[test]
fn conflicting_transitions_and_forged_process_dependencies() -> Result<()> {
    let cancel = q::CancelProcess::request(PROCESS)?;
    let proof = review(&cancel, QaasChange::CancelProcess)
        .evidence(process_ev())
        .state("running");
    for bad in [
        process("completed"),
        process("cancelled").replace(APP, OTHER),
        process("cancelled").replace(PLATFORM, OTHER),
        process("cancelled").replace(PROJECT, OTHER),
        process("cancelled").replace(SESSION, &format!(r#"{SESSION}","{SESSION}"#)),
        plus(&process("cancelling"), &format!(r#""finished_at":"{END}""#)),
    ] {
        rejected(&cancel, approved(&proof), &bad)?;
    }
    for bad in [
        plus(&process("completed"), r#""progress":0"#),
        plus(&process("running"), r#""progress":2"#),
        plus(
            &process("completed"),
            &format!(r#""finished_at":"{START}","started_at":"{END}""#),
        ),
    ] {
        rejected(&q::GetProcess::request(PROCESS)?, cx(), &bad)?;
    }
    let cancel = q::CancelJob::request(JOB)?;
    let proof = review(&cancel, QaasChange::CancelJob)
        .evidence(job_ev())
        .state("running");
    rejected(&cancel, approved(&proof), &job("completed"))?;
    let stop = q::TerminateSession::request(SESSION)?;
    let proof = review(&stop, QaasChange::TerminateSession)
        .evidence(session_ev())
        .state("running")
        .include_dependents();
    rejected(&stop, approved(&proof), &session("running"))?;
    rejected(
        &stop,
        approved(&proof),
        &session("stopped").replace(PLATFORM, OTHER),
    )?;
    Ok(())
}

#[test]
fn catalog_and_paging_do_not_relabel_foreign_data() -> Result<()> {
    let platform = catalog::platform();
    let get = q::GetPlatform::request(PLATFORM)?;
    for bad in [
        platform.replace("quantum.scw.eu", "qaas.scw.eu"),
        platform.replace("platforms/", "jobs/"),
        platform.replace(r#""units":"1""#, r#""units":"-1""#),
        platform.replace("20s", "90s"),
        plus(
            &platform,
            r#""price_per_shot":{"units":"0","currency_code":"USD","nanos":1}"#,
        ),
        plus(
            &platform,
            r#""documentation_url":"http://storage.example.test/help""#,
        ),
        plus(&platform, r#""payload":"opaque-fixture""#),
        plus(&platform, r#""unrecognized":{"token":"opaque-fixture"}"#),
    ] {
        rejected(&get, cx(), &bad)?;
    }
    let apps = q::ListApplications::request()?.with(q::ListApplications::NAME, "demo")?;
    let item = catalog::application();
    for bad in [
        page("applications", &item.replace("demo", "other")),
        page(
            "applications",
            &item.replace(PLATFORM, &format!(r#"{PLATFORM}","{PLATFORM}"#)),
        ),
        format!(r#"{{"applications":[{item},{item}],"total_count":2}}"#),
        plus(&page("applications", &item), r#""TOKEN":"opaque-fixture""#),
        format!(r#"{{"applications":[{item}]}}"#),
        format!(r#"{{"applications":[{item}],"total_count":0}}"#),
    ] {
        rejected(&apps, cx(), &bad)?;
    }
    let list = q::ListSessions::request(PROJECT)?
        .with(q::ListSessions::PLATFORM_ID, PLATFORM)?
        .with(q::ListSessions::TAGS, &["one"])?
        .with(q::ListSessions::PAGE_SIZE, 1)?;
    let first = session("running");
    let second = first.replace(SESSION, OTHER);
    for bad in [
        page("sessions", &first.replace(PROJECT, OTHER)),
        page("sessions", &first.replace(PLATFORM, OTHER)),
        page("sessions", &first.replace("one", "two")),
        format!(r#"{{"sessions":[{first},{second}],"total_count":2}}"#),
    ] {
        rejected(&list, cx(), &bad)?;
    }
    let acls = q::ListSessionACLs::request(SESSION)?;
    let proof = review(&acls, QaasChange::Inspect).evidence(session_ev());
    rejected(
        &acls,
        approved(&proof),
        r#"{"acls":["read_job","read_job"],"total_count":2}"#,
    )?;
    Ok(())
}
