use super::*;

#[test]
fn product_review_is_exact_and_cannot_survive_replacement() -> Result<()> {
    let model = q::CreateModel::request(PROJECT, OPAQUE)?;
    let proof = review(&model, QaasChange::CreateModel).priced(price());
    for wrong in [
        QaasReview::default(),
        QaasReview::new(org(), QaasChange::CreateModel, &model).priced(price()),
        review(&model, QaasChange::CreateProcess).priced(price()),
        review(&model, QaasChange::CreateModel),
    ] {
        approved(&wrong).rejects(&model, ContractError::Intent);
    }
    for intent in [
        Intent::default().review_qaas(&proof),
        approved(&proof).intent.accept_contract(),
        approved(&proof).intent.review_qaas(&QaasReview::default()),
    ] {
        Case { intent, ..cx() }.rejects(&model, ContractError::Intent);
    }
    let different = String::from(OPAQUE);
    approved(&proof).rejects(
        &q::CreateModel::request(PROJECT, &different)?,
        ContractError::Intent,
    );
    approved(&proof).rejects(
        &q::CreateModel::request(OTHER, OPAQUE)?,
        ContractError::Scope,
    );
    approved(&proof).rejects(
        &q::CreateModel::request(PROJECT, "")?,
        ContractError::Missing,
    );
    assert_eq!(format!("{model:?}"), "Record([redacted])");
    let list = q::ListJobs::request()?
        .with(q::ListJobs::SESSION_ID, SESSION)?
        .with(q::ListJobs::TAGS, &["one", "two"])?
        .with(q::ListJobs::PAGE, 1)?;
    let selected = review(&list, QaasChange::Inspect).evidence(session_ev());
    for changed in [
        q::ListJobs::request()?
            .with(q::ListJobs::SESSION_ID, SESSION)?
            .with(q::ListJobs::TAGS, &["two", "one"])?
            .with(q::ListJobs::PAGE, 1)?,
        q::ListJobs::request()?
            .with(q::ListJobs::SESSION_ID, SESSION)?
            .with(q::ListJobs::TAGS, &["one", "two"])?
            .with(q::ListJobs::PAGE, 2)?,
        list_without_page()?,
    ] {
        approved(&selected).rejects(&changed, ContractError::Intent);
    }
    Ok(())
}

fn list_without_page() -> Result<Record<'static, q::ListJobs>> {
    q::ListJobs::request()?
        .with(q::ListJobs::SESSION_ID, SESSION)?
        .with(q::ListJobs::TAGS, &["one", "two"])
}

#[test]
fn sensitive_opt_in_is_not_resource_or_selection_evidence() -> Result<()> {
    let request = q::GetJob::request(JOB)?;
    let proof = review(&request, QaasChange::Inspect).evidence(job_ev());
    Case {
        account: org(),
        ..approved(&proof)
    }
    .rejects(&request, ContractError::Scope);
    approved(&proof).rejects(&q::GetJobCircuit::request(JOB)?, ContractError::Intent);
    approved(&proof).rejects(&q::GetJob::request(OTHER)?, ContractError::Intent);
    approved(&proof.evidence(session_ev())).rejects(&request, ContractError::Intent);
    approved(&proof.evidence(QaasEvidence::Job {
        id: id(OTHER),
        session: id(SESSION),
    }))
    .rejects(&request, ContractError::Scope);
    let list = q::ListJobs::request()?;
    approved(&review(&list, QaasChange::Inspect)).rejects(&list, ContractError::Intent);
    let both = list_without_page()?.with(q::ListJobs::PROJECT_ID, PROJECT)?;
    approved(&review(&both, QaasChange::Inspect).evidence(session_ev()))
        .rejects(&both, ContractError::Combination);
    let wide = q::ListBookings::request()?.with(q::ListBookings::PLATFORM_ID, PLATFORM)?;
    approved(&review(&wide, QaasChange::Inspect).evidence(QaasEvidence::Platform(id(PLATFORM))))
        .rejects(&wide, ContractError::Intent);
    let all = q::ListBookings::request()?;
    approved(&review(&all, QaasChange::Inspect)).rejects(&all, ContractError::Intent);
    let acl = q::ListSessionACLs::request(SESSION)?;
    approved(&review(&acl, QaasChange::Inspect).evidence(job_ev()))
        .rejects(&acl, ContractError::Intent);
    cx().rejects(&q::ListModels::request(OTHER)?, ContractError::Scope);
    cx().rejects(
        &q::ListSessions::request(PROJECT)?.with(q::ListSessions::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    cx().rejects(
        &q::ListProcesses::request(PROJECT)?.with(q::ListProcesses::PAGE, 0)?,
        ContractError::Value,
    );
    cx().rejects(
        &q::ListApplications::request()?
            .with(q::ListApplications::APPLICATION_TYPE, "unknown_type")?,
        ContractError::Value,
    );
    Ok(())
}

#[test]
fn opaque_submission_does_not_authorize_another_field_or_dimension() -> Result<()> {
    let circuit = q::JobCircuit::object()?.with(q::JobCircuit::QISKIT_CIRCUIT, OPAQUE)?;
    let req = q::CreateJob::request("demo", SESSION, &circuit, "2s")?;
    let proof = job_review(&req);
    let other = q::JobCircuit::object()?.with(q::JobCircuit::PERCEVAL_CIRCUIT, OPAQUE)?;
    for swap in [
        q::CreateJob::request("other", SESSION, &circuit, "2s")?,
        q::CreateJob::request("demo", OTHER, &circuit, "2s")?,
        q::CreateJob::request("demo", SESSION, &other, "2s")?,
        q::CreateJob::request("demo", SESSION, &circuit, "3s")?,
        q::CreateJob::request("demo", SESSION, &circuit, "2s")?
            .with(q::CreateJob::MODEL_ID, MODEL)?,
    ] {
        approved(&proof).rejects(&swap, ContractError::Intent);
    }
    for counts in [
        QaasDimensions {
            qubits: 0,
            ..COUNTS
        },
        QaasDimensions { shots: 0, ..COUNTS },
        QaasDimensions {
            circuits: 0,
            ..COUNTS
        },
        QaasDimensions {
            qubits: 3,
            ..COUNTS
        },
        QaasDimensions {
            shots: u32::MAX,
            ..COUNTS
        },
        QaasDimensions {
            circuits: 5,
            ..COUNTS
        },
    ] {
        approved(&proof.capacity(id(PLATFORM), counts, LIMITS)).rejects(&req, ContractError::Limit);
    }
    approved(&proof.capacity(id(OTHER), COUNTS, LIMITS)).rejects(&req, ContractError::Scope);
    approved(&proof.duration_limit(dur("1.999999999s"))).rejects(&req, ContractError::Limit);
    approved(&proof.state("starting")).rejects(&req, ContractError::Intent);
    let with_model = q::CreateJob::request("demo", SESSION, &circuit, "2s")?
        .with(q::CreateJob::MODEL_ID, MODEL)?;
    approved(&job_review(&with_model)).rejects(&with_model, ContractError::Intent);
    approved(&job_review(&with_model).model(id(OTHER))).rejects(&with_model, ContractError::Scope);
    let new = q::CreateProcess::request(PROJECT, PLATFORM, APP, "demo")?;
    let ok_proc = processes::proof(&new);
    approved(&ok_proc.state("maintenance")).rejects(&new, ContractError::Intent);
    approved(&ok_proc.evidence(QaasEvidence::Compatibility {
        application: id(OTHER),
        platform: id(PLATFORM),
    }))
    .rejects(&new, ContractError::Scope);
    approved(&ok_proc.capacity(id(PLATFORM), LIMITS, COUNTS)).rejects(&new, ContractError::Limit);
    Ok(())
}

#[test]
fn no_terminal_or_implicit_cascade_authority() -> Result<()> {
    let cancel = q::CancelJob::request(JOB)?;
    let proof = review(&cancel, QaasChange::CancelJob).evidence(job_ev());
    for state in ["completed", "error", "cancelled", "cancelling", "future"] {
        approved(&proof.state(state)).rejects(&cancel, ContractError::Intent);
    }
    let delete = q::DeleteJob::request(JOB)?;
    let proof = review(&delete, QaasChange::DeleteJob).evidence(job_ev());
    for state in ["running", "waiting", "cancelling", "unknown_status"] {
        approved(&proof.state(state)).rejects(&delete, ContractError::Intent);
    }
    let cancel = q::CancelProcess::request(PROCESS)?;
    let proof = review(&cancel, QaasChange::CancelProcess).evidence(process_ev());
    approved(&proof.state("cancelled")).rejects(&cancel, ContractError::Intent);
    let delete = q::DeleteProcess::request(PROCESS)?;
    let proof = review(&delete, QaasChange::DeleteProcess).evidence(process_ev());
    approved(&proof.state("completed")).rejects(&delete, ContractError::Intent);
    approved(&proof.state("running").include_dependents()).rejects(&delete, ContractError::Intent);
    let stop = q::TerminateSession::request(SESSION)?;
    let proof = review(&stop, QaasChange::TerminateSession).evidence(session_ev());
    approved(&proof.state("running")).rejects(&stop, ContractError::Intent);
    approved(&proof.state("stopping").include_dependents()).rejects(&stop, ContractError::Intent);
    let delete = q::DeleteSession::request(SESSION)?;
    let proof = review(&delete, QaasChange::DeleteSession).evidence(session_ev());
    approved(&proof.state("stopped")).rejects(&delete, ContractError::Intent);
    approved(&proof.state("running").include_dependents()).rejects(&delete, ContractError::Intent);
    let patch = q::UpdateBooking::request(BOOKING)?.with(q::UpdateBooking::DESCRIPTION, "demo")?;
    let proof =
        review(&patch, QaasChange::UpdateBooking).evidence(QaasEvidence::Booking(id(BOOKING)));
    approved(&proof.state("cancelled")).rejects(&patch, ContractError::Intent);
    cx().rejects(&q::UpdateSession::request(SESSION)?, ContractError::Missing);
    cx().rejects(&q::UpdateProcess::request(PROCESS)?, ContractError::Missing);
    cx().rejects(
        &q::UpdateJob::request(JOB)?.with_null(q::UpdateJob::NAME)?,
        ContractError::Value,
    );
    Ok(())
}
