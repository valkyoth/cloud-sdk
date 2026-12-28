use super::*;
use crate::workflow::{TaskKey, TaskStop, TaskWaiter, WaitError};
use cloud_sdk::action_polling::{
    ActionPollError, ActionPollLimits, ActionPollStep, ExponentialBackoff, PollRequestStep,
    ProgressPolicy,
};
use cloud_sdk::authentication::ScopeValue;
use cloud_sdk::retry::{MonotonicDuration as Delay, MonotonicInstant as At};

fn waiter(key: TaskKey<'_>) -> TaskWaiter<'_> {
    let limits = ok(ActionPollLimits::new(
        3,
        Delay::new(4),
        Delay::new(7),
        Delay::new(10),
    ));
    let backoff = ok(ExponentialBackoff::new(Delay::new(2), Delay::new(4), 2));
    TaskWaiter::new(
        key,
        limits,
        ProgressPolicy::Nondecreasing,
        At::new(0),
        backoff,
    )
}

fn job_poll(state: &str) -> Result<ControlResponse<q::GetJob>> {
    let get = q::GetJob::request(JOB)?;
    let proof = review(&get, QaasChange::Inspect).evidence(job_ev());
    Ok(run(
        &proof,
        q::GetJob::request(JOB)?,
        Method::Get,
        &format!("jobs/{JOB}"),
        None,
        &job(state),
    ))
}

#[test]
fn explicit_gets_bind_attempt_parent_and_resource() -> Result<()> {
    let get = q::GetJob::request(JOB)?;
    let select = ok(ScopeValue::new("one-observation"));
    let key = get.qaas_task(project(), select)?;
    assert_eq!(
        get.qaas_task(org(), select).err(),
        Some(ContractError::Scope)
    );
    let mut poll = waiter(key);
    assert_eq!(
        poll.next_request(key, At::new(0)),
        Ok(PollRequestStep::Request)
    );
    let first = job_poll("running")?;
    let obs = get.qaas_observation(project(), select, &first, id(SESSION))?;
    assert!(
        matches!(poll.observe(obs,At::new(1)),Ok(ActionPollStep::Delay(n)) if n==Delay::new(2))
    );
    assert_eq!(
        poll.next_request(key, At::new(2)),
        Ok(PollRequestStep::Delay(Delay::new(1)))
    );
    assert_eq!(
        poll.next_request(key, At::new(3)),
        Ok(PollRequestStep::Request)
    );
    let final_reply = job_poll("completed")?;
    let finished = get.qaas_observation(project(), select, &final_reply, id(SESSION))?;
    assert!(matches!(
        poll.observe(finished, At::new(4)),
        Ok(ActionPollStep::Complete)
    ));
    assert!(poll.is_terminal());
    assert_eq!(
        get.qaas_observation(project(), select, &first, id(OTHER))
            .err(),
        Some(ContractError::Scope)
    );
    assert_eq!(
        q::GetJob::request(OTHER)?
            .qaas_observation(project(), select, &first, id(SESSION))
            .err(),
        Some(ContractError::Scope)
    );
    let mut changed = waiter(key);
    assert_eq!(
        changed.next_request(key, At::new(0)),
        Ok(PollRequestStep::Request)
    );
    let stale = get.qaas_observation(
        project(),
        ok(ScopeValue::new("another-attempt")),
        &first,
        id(SESSION),
    )?;
    assert!(matches!(
        changed.observe(stale, At::new(1)),
        Err(WaitError::WrongTask)
    ));
    assert!(changed.is_terminal());
    Ok(())
}

#[test]
fn local_and_remote_cancellation_are_different_terminal_outcomes() -> Result<()> {
    let get = q::GetJob::request(JOB)?;
    let select = ok(ScopeValue::new("another-observation"));
    let key = get.qaas_task(project(), select)?;
    let mut local = waiter(key);
    assert_eq!(
        local.next_request(key, At::new(0)),
        Ok(PollRequestStep::Request)
    );
    assert_eq!(local.cancel(At::new(1)), Ok(PollRequestStep::Cancelled));
    let late = get.qaas_observation(project(), select, &job_poll("completed")?, id(SESSION))?;
    assert!(matches!(
        local.observe(late, At::new(2)),
        Err(WaitError::Poll(ActionPollError::Terminal))
    ));
    for state in ["error", "cancelled", "future", "cancelling"] {
        let mut poll = waiter(key);
        assert_eq!(
            poll.next_request(key, At::new(0)),
            Ok(PollRequestStep::Request)
        );
        let next = get.qaas_observation(project(), select, &job_poll(state)?, id(SESSION))?;
        let step = ok(poll.observe(next, At::new(1)));
        assert!(matches!(
            (state, step),
            ("error", ActionPollStep::Failed(TaskStop::Failed(_)))
                | ("cancelled", ActionPollStep::Failed(TaskStop::Cancelled))
                | ("future", ActionPollStep::Failed(TaskStop::Unknown))
                | ("cancelling", ActionPollStep::Delay(_))
        ));
    }
    Ok(())
}

#[test]
fn readiness_is_specific_to_a_session_booking_or_process() -> Result<()> {
    let select = ok(ScopeValue::new("one-selection"));
    let req = q::GetSession::request(SESSION)?;
    let key = req.qaas_task(project(), select)?;
    let mut poll = waiter(key);
    assert_eq!(
        poll.next_request(key, At::new(0)),
        Ok(PollRequestStep::Request)
    );
    let checked = read(
        q::GetSession::request(SESSION)?,
        &format!("sessions/{SESSION}"),
        &session("running"),
    );
    let obs = req.qaas_observation(project(), select, &checked, id(PLATFORM))?;
    assert!(matches!(
        poll.observe(obs, At::new(1)),
        Ok(ActionPollStep::Complete)
    ));
    assert_eq!(
        req.qaas_observation(project(), select, &checked, id(OTHER))
            .err(),
        Some(ContractError::Scope)
    );
    let foreign = AccountScope::Project(ok(ProjectId::new(OTHER)));
    assert_eq!(
        req.qaas_observation(foreign, select, &checked, id(PLATFORM))
            .err(),
        Some(ContractError::Scope)
    );
    let req = q::GetProcess::request(PROCESS)?;
    let key = req.qaas_task(project(), select)?;
    let mut poll = waiter(key);
    assert_eq!(
        poll.next_request(key, At::new(0)),
        Ok(PollRequestStep::Request)
    );
    let checked = read(
        q::GetProcess::request(PROCESS)?,
        &format!("processes/{PROCESS}"),
        &process("completed"),
    );
    let obs = req.qaas_observation(project(), select, &checked, id(APP), id(PLATFORM))?;
    assert!(matches!(
        poll.observe(obs, At::new(1)),
        Ok(ActionPollStep::Complete)
    ));
    for (app, target) in [(APP, OTHER), (OTHER, PLATFORM)] {
        assert_eq!(
            req.qaas_observation(project(), select, &checked, id(app), id(target))
                .err(),
            Some(ContractError::Scope)
        );
    }
    let req = q::GetBooking::request(BOOKING)?;
    let key = req.qaas_task(project(), select)?;
    let mut poll = waiter(key);
    assert_eq!(
        poll.next_request(key, At::new(0)),
        Ok(PollRequestStep::Request)
    );
    let checked = run(
        &review(&req, QaasChange::Inspect).evidence(QaasEvidence::Booking(id(BOOKING))),
        q::GetBooking::request(BOOKING)?,
        Method::Get,
        &format!("bookings/{BOOKING}"),
        None,
        &slot("validated"),
    );
    let obs = req.qaas_observation(project(), select, &checked)?;
    assert!(matches!(
        poll.observe(obs, At::new(1)),
        Ok(ActionPollStep::Complete)
    ));
    assert_eq!(
        q::GetBooking::request(OTHER)?
            .qaas_observation(project(), select, &checked)
            .err(),
        Some(ContractError::Scope)
    );
    Ok(())
}
