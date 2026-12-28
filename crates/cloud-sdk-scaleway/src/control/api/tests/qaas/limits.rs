use super::*;
use q::CreateSessionRequestBookingDemand as Demand;

#[test]
fn one_nonempty_opaque_field_and_explicit_duration() -> Result<()> {
    for (input, error) in [
        (q::JobCircuit::object()?, ContractError::Combination),
        (
            q::JobCircuit::object()?.with(q::JobCircuit::PERCEVAL_CIRCUIT, "")?,
            ContractError::Missing,
        ),
        (
            q::JobCircuit::object()?
                .with(q::JobCircuit::PERCEVAL_CIRCUIT, OPAQUE)?
                .with(q::JobCircuit::QISKIT_CIRCUIT, OPAQUE)?,
            ContractError::Combination,
        ),
        (
            q::JobCircuit::object()?
                .with(q::JobCircuit::PERCEVAL_CIRCUIT, OPAQUE)?
                .with_null(q::JobCircuit::QISKIT_CIRCUIT)?,
            ContractError::Combination,
        ),
    ] {
        let request = q::CreateJob::request("demo", SESSION, &input, "2s")?;
        approved(&job_review(&request)).rejects(&request, error);
    }
    let input = q::JobCircuit::object()?.with(q::JobCircuit::PERCEVAL_CIRCUIT, OPAQUE)?;
    for (time, error) in [
        ("0s", ContractError::Value),
        ("-0.001s", ContractError::Value),
        ("15.000000001s", ContractError::Limit),
    ] {
        let request = q::CreateJob::request("demo", SESSION, &input, time)?;
        approved(&job_review(&request)).rejects(&request, error);
    }
    for bad in ["10", "NaNs", "1.9999999999s", "1e3s"] {
        let request = q::CreateJob::request("demo", SESSION, &input, bad)?;
        let proof = job_review(&request);
        let case = approved(&proof);
        assert!(
            case.client::<q::CreateJob>(&[])
                .prepare(&request, case.intent)
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn opaque_byte_limits_are_transport_only() -> Result<()> {
    let full = "x".repeat(256 * 1024);
    let oversize = format!("{full}x");
    let input = q::JobCircuit::object()?.with(q::JobCircuit::PERCEVAL_CIRCUIT, &oversize)?;
    let bad = q::CreateJob::request("demo", SESSION, &input, "2s")?;
    approved(&job_review(&bad)).rejects(&bad, ContractError::Limit);
    let model = q::CreateModel::request(PROJECT, &oversize)?;
    cx().rejects(&model, ContractError::Limit);
    let model = q::CreateModel::request(PROJECT, &full)?;
    let proof = review(&model, QaasChange::CreateModel).priced(price());
    let case = approved(&proof);
    let client = case.client::<q::CreateModel>(&[]);
    let prepared = client.prepare(&model, case.intent)?;
    prepared.inspect(|_, _, body| assert!(body.is_some_and(|b| b.len() > full.len())))?;
    let large = "y".repeat(64 * 1024 + 1);
    let request = q::CreateProcess::request(PROJECT, PLATFORM, APP, "demo")?
        .with(q::CreateProcess::INPUT, &large)?;
    cx().rejects(&request, ContractError::Limit);
    let request = q::CreateSession::request(PROJECT, PLATFORM, "10s")?
        .with(q::CreateSession::PARAMETERS, &large)?;
    cx().rejects(&request, ContractError::Limit);
    let request = q::UpdateJob::request(JOB)?.with(q::UpdateJob::TAGS, &["x", "x"])?;
    cx().rejects(&request, ContractError::Duplicate);
    let request = q::ListJobs::request()?.with(q::ListJobs::TAGS, &["x"; 65])?;
    cx().rejects(&request, ContractError::Limit);
    Ok(())
}

#[test]
fn booking_limits_bind_platform_start_span_and_quotas() -> Result<()> {
    let demand = Demand::object()?
        .with(Demand::STARTED_AT, START)?
        .with(Demand::FINISHED_AT, END)?;
    let req = q::CreateSession::request(PROJECT, PLATFORM, "30s")?
        .with(q::CreateSession::BOOKING_DEMAND, &demand)?;
    let review = sessions::proof(&req);
    approved(&review).rejects(&req, ContractError::Intent);
    approved(&review.booking(QaasBooking {
        platform: id(OTHER),
        ..booking()
    }))
    .rejects(&req, ContractError::Scope);
    for unavailable in [
        QaasBooking {
            remaining_day: 0,
            ..booking()
        },
        QaasBooking {
            remaining_week: 0,
            ..booking()
        },
        QaasBooking {
            earliest: at(END),
            ..booking()
        },
        QaasBooking {
            maximum: dur("59.999999999s"),
            ..booking()
        },
        QaasBooking {
            minimum: dur("61s"),
            ..booking()
        },
    ] {
        approved(&review.booking(unavailable)).rejects(&req, ContractError::Limit);
    }
    for (data, error) in [
        (
            Demand::object()?.with(Demand::STARTED_AT, START)?,
            ContractError::Missing,
        ),
        (
            Demand::object()?
                .with(Demand::STARTED_AT, END)?
                .with(Demand::FINISHED_AT, START)?,
            ContractError::Combination,
        ),
        (
            Demand::object()?
                .with(Demand::STARTED_AT, START)?
                .with(Demand::FINISHED_AT, START)?,
            ContractError::Combination,
        ),
        (
            Demand::object()?
                .with(Demand::STARTED_AT, START)?
                .with(Demand::FINISHED_AT, "2026-03-01T10:00:29Z")?,
            ContractError::Limit,
        ),
        (
            Demand::object()?
                .with(Demand::STARTED_AT, START)?
                .with(Demand::FINISHED_AT, END)?
                .with(Demand::TIME_ZONE, "../Paris")?,
            ContractError::Value,
        ),
    ] {
        let request = q::CreateSession::request(PROJECT, PLATFORM, "30s")?
            .with(q::CreateSession::BOOKING_DEMAND, &data)?;
        approved(&sessions::proof(&request).booking(booking())).rejects(&request, error);
    }
    Ok(())
}

#[test]
fn session_patch_reviews_the_effective_pair_and_unchanged_budget() -> Result<()> {
    let req = q::CreateSession::request(PROJECT, PLATFORM, "30s")?
        .with(q::CreateSession::MAX_IDLE_DURATION, "31s")?;
    approved(&sessions::proof(&req)).rejects(&req, ContractError::Combination);
    let req = q::CreateSession::request(PROJECT, PLATFORM, "30s")?
        .with(q::CreateSession::MODEL_ID, MODEL)?;
    approved(&sessions::proof(&req)).rejects(&req, ContractError::Intent);
    approved(&sessions::proof(&req).model(id(OTHER))).rejects(&req, ContractError::Scope);
    let patch = q::UpdateSession::request(SESSION)?.with(q::UpdateSession::MAX_DURATION, "5s")?;
    let proof = review(&patch, QaasChange::UpdateSession)
        .evidence(session_ev())
        .state("running")
        .priced(price())
        .duration_limit(dur("30s"));
    approved(&proof).rejects(&patch, ContractError::Intent);
    approved(&proof.previous_durations(dur("30s"), Some(dur("8s"))))
        .rejects(&patch, ContractError::Combination);
    let rename = q::UpdateSession::request(SESSION)?.with(q::UpdateSession::NAME, "new")?;
    let proof = review(&rename, QaasChange::UpdateSession)
        .evidence(session_ev())
        .state("running")
        .priced(price())
        .previous_durations(dur("30s"), None)
        .duration_limit(dur("20s"));
    approved(&proof).rejects(&rename, ContractError::Limit);
    Ok(())
}
