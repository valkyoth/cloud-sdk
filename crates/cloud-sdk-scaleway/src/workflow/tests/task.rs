use super::*;
use cloud_sdk::action_polling::{
    ActionPollError, ActionPollLimits, ActionPollStep, ExponentialBackoff, PollRequestStep,
    ProgressObservation, ProgressPolicy,
};
use cloud_sdk::async_resource::{
    AsyncProgressStep, AsyncResourceId, AsyncResourceStatus as Status, AsyncResourceText,
    AsyncResourceTimestamp, AsyncTask, AsyncTaskError, AsyncTaskParts,
};
use cloud_sdk::retry::{MonotonicDuration as Duration, MonotonicInstant as Instant};

fn task_key() -> TaskKey<'static> {
    TaskKey::new(
        workflow("job-a"),
        ok(AsyncResourceId::new("id")),
        ok(AsyncResourceText::new("create")),
    )
}

fn waiter(key: TaskKey<'_>, count: u32) -> TaskWaiter<'_> {
    let bounds = ok(ActionPollLimits::new(
        count,
        Duration::new(4),
        Duration::new(7),
        Duration::new(10),
    ));
    let backoff = ok(ExponentialBackoff::new(
        Duration::new(2),
        Duration::new(4),
        2,
    ));
    TaskWaiter::new(
        key,
        bounds,
        ProgressPolicy::Nondecreasing,
        Instant::new(0),
        backoff,
    )
}

fn snapshot(state: Status, percent: u8) -> TaskObservation<'static> {
    ok(TaskObservation::new(
        task_key(),
        TaskState::Known(state),
        &[],
    ))
    .with_progress(ProgressObservation::Percent(percent))
}

fn request(poller: &mut TaskWaiter<'_>, at: u64) {
    assert_eq!(
        poller.next_request(task_key(), Instant::new(at)),
        Ok(PollRequestStep::Request)
    );
}

#[test]
fn polling_is_bounded_and_only_success_is_complete() {
    let mut poller = waiter(task_key(), 3);
    assert!(matches!(
        poller.observe(snapshot(Status::Running, 0), Instant::new(0)),
        Err(WaitError::Poll(ActionPollError::UnexpectedObservation))
    ));
    request(&mut poller, 0);
    assert_eq!(
        poller.next_request(task_key(), Instant::new(0)),
        Err(WaitError::Poll(ActionPollError::ResponsePending))
    );
    assert!(matches!(
        poller.observe(snapshot(Status::Running, 25), Instant::new(1)),
        Ok(ActionPollStep::Delay(d)) if d == Duration::new(2)
    ));
    assert_eq!(
        poller.next_request(task_key(), Instant::new(2)),
        Ok(PollRequestStep::Delay(Duration::new(1)))
    );
    request(&mut poller, 3);
    assert!(matches!(
        poller.observe(snapshot(Status::Running, 25), Instant::new(3)),
        Ok(ActionPollStep::Delay(d)) if d == Duration::new(4)
    ));
    request(&mut poller, 7);
    assert!(matches!(
        poller.observe(snapshot(Status::Succeeded, 100), Instant::new(8)),
        Ok(ActionPollStep::Complete)
    ));
    assert_eq!(poller.observations(), 3);
    assert_eq!(poller.cumulative_delay(), Duration::new(6));
    assert!(poller.is_terminal());
    assert_eq!(
        poller.next_request(task_key(), Instant::new(8)),
        Err(WaitError::Poll(ActionPollError::Terminal))
    );
}

#[test]
fn exhaustion_rollback_timeout_and_cancellation_stop_polling() {
    let mut once = waiter(task_key(), 1);
    request(&mut once, 0);
    assert!(matches!(
        once.observe(snapshot(Status::Pending, 0), Instant::new(0)),
        Err(WaitError::Poll(ActionPollError::ObservationLimitExceeded))
    ));
    assert!(once.is_terminal());
    let mut rollback = waiter(task_key(), 3);
    request(&mut rollback, 2);
    assert!(matches!(
        rollback.observe(snapshot(Status::Scheduled, 0), Instant::new(1)),
        Err(WaitError::Poll(ActionPollError::MonotonicRollback))
    ));
    let mut timeout = waiter(task_key(), 3);
    assert_eq!(
        timeout.next_request(task_key(), Instant::new(10)),
        Ok(PollRequestStep::TimedOut)
    );
    let mut cancel = waiter(task_key(), 3);
    request(&mut cancel, 0);
    assert_eq!(
        cancel.cancel(Instant::new(1)),
        Ok(PollRequestStep::Cancelled)
    );
    assert!(matches!(
        cancel.observe(snapshot(Status::Succeeded, 100), Instant::new(2)),
        Err(WaitError::Poll(ActionPollError::Terminal))
    ));
    let mut regressed = waiter(task_key(), 3);
    request(&mut regressed, 0);
    assert!(
        regressed
            .observe(snapshot(Status::Running, 50), Instant::new(0))
            .is_ok()
    );
    request(&mut regressed, 2);
    assert!(matches!(
        regressed.observe(snapshot(Status::Running, 49), Instant::new(2)),
        Err(WaitError::Poll(ActionPollError::ProgressRegressed))
    ));
}

#[test]
fn foreign_task_response_is_terminal_but_wrong_admission_is_not() {
    let mut poller = waiter(task_key(), 2);
    let foreign = TaskKey::new(
        workflow("job-b"),
        ok(AsyncResourceId::new("id")),
        ok(AsyncResourceText::new("create")),
    );
    assert_eq!(
        poller.next_request(foreign, Instant::new(0)),
        Err(WaitError::WrongTask)
    );
    request(&mut poller, 0);
    let observation = ok(TaskObservation::new(
        foreign,
        TaskState::Known(Status::Succeeded),
        &[],
    ));
    assert!(matches!(
        poller.observe(observation, Instant::new(1)),
        Err(WaitError::WrongTask)
    ));
    assert!(poller.is_terminal());
    assert_eq!(poller.observations(), 0);
}

#[test]
fn contradictory_success_remote_failure_and_intervention_never_complete() {
    let message = ok(AsyncResourceText::new("remote failure"));
    let errors = [AsyncTaskError::new(message)];
    let steps = [AsyncProgressStep::new(message, Status::Failed)];
    let timestamp = ok(AsyncResourceTimestamp::parse("2026-01-02T03:04:05Z"));
    for (status, errors, progress) in [
        (Status::Succeeded, errors.as_slice(), &[][..]),
        (Status::Succeeded, &[], steps.as_slice()),
        (Status::Failed, errors.as_slice(), &[]),
        (Status::WaitingForInput, &[], &[]),
        (Status::Succeeded, &[], &[]),
        (Status::Running, &[], &[]),
    ] {
        let task = ok(AsyncTask::new(AsyncTaskParts {
            id: ok(AsyncResourceId::new("task")),
            kind: ok(AsyncResourceText::new("setup")),
            status,
            link: None,
            message: None,
            created_at: timestamp,
            updated_at: timestamp,
            started_at: Some(timestamp),
            finished_at: status.is_terminal().then_some(timestamp),
            errors,
            progress,
        }));
        let origin = workflow("job-a");
        let key = TaskKey::from_task(origin, &task);
        let mut poller = waiter(key, 2);
        assert_eq!(
            poller.next_request(key, Instant::new(0)),
            Ok(PollRequestStep::Request)
        );
        let observation = TaskObservation::from_task(origin, &task);
        let result = ok(poller.observe(observation, Instant::new(1)));
        match status {
            Status::Failed => assert!(matches!(
                result,
                ActionPollStep::Failed(TaskStop::Failed([_]))
            )),
            Status::WaitingForInput => assert!(matches!(
                result,
                ActionPollStep::Failed(TaskStop::WaitingForInput)
            )),
            Status::Running => assert!(matches!(result, ActionPollStep::Delay(_))),
            _ if !errors.is_empty() || !progress.is_empty() => {
                assert!(matches!(
                    result,
                    ActionPollStep::Failed(TaskStop::ContradictorySuccess(_))
                ));
            }
            _ => assert!(matches!(result, ActionPollStep::Complete)),
        }
    }
}

#[test]
fn timestamp_free_unknown_and_cancelled_states_stop_without_success() {
    let errors = [AsyncTaskError::new(ok(AsyncResourceText::new("detail")))];
    for state in [
        TaskState::Cancelled,
        TaskState::Unknown,
        TaskState::Known(Status::WaitingForInput),
        TaskState::Known(Status::Failed),
        TaskState::Known(Status::Succeeded),
    ] {
        let mut poller = waiter(task_key(), 2);
        request(&mut poller, 0);
        let observation = ok(TaskObservation::new(task_key(), state, &errors));
        let result = ok(poller.observe(observation, Instant::new(1)));
        assert!(matches!(result, ActionPollStep::Failed(_)));
        assert!(poller.is_terminal());
    }
}

#[test]
fn malformed_terminal_percentage_cannot_be_reported_as_success() {
    for progress in [
        ProgressObservation::Percent(101),
        ProgressObservation::Reset(255),
    ] {
        let mut poller = waiter(task_key(), 2);
        request(&mut poller, 0);
        let observation = snapshot(Status::Succeeded, 100).with_progress(progress);
        assert!(matches!(
            poller.observe(observation, Instant::new(1)),
            Err(WaitError::Poll(ActionPollError::InvalidProgress))
        ));
        assert!(poller.is_terminal());
    }
}
