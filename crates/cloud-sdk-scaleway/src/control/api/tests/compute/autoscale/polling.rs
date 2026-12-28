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

#[test]
fn separate_polls_are_bounded_by_identity_delay_and_cancellation() -> Result<()> {
    let watch = review::<GetGroup>(&[ID]).capacity(OTHER, 8);
    let nonce = ok(ScopeValue::new("one-observation"));
    let key = watch.group_task(nonce)?;
    let mut poll = waiter(key);
    assert_eq!(
        poll.next_request(key, At::new(0)),
        Ok(PollRequestStep::Request)
    );
    let observation = watch.group_observation(nonce, &read("refreshing")?)?;
    assert!(matches!(poll.observe(observation,At::new(1)),
        Ok(ActionPollStep::Delay(d)) if d==Delay::new(2)));
    assert_eq!(
        poll.next_request(key, At::new(2)),
        Ok(PollRequestStep::Delay(Delay::new(1)))
    );
    assert_eq!(
        poll.next_request(key, At::new(3)),
        Ok(PollRequestStep::Request)
    );
    let active = read("active")?;
    let result = poll.observe(watch.group_observation(nonce, &active)?, At::new(4));
    assert!(matches!(result, Ok(ActionPollStep::Complete)));
    let mut cancelled = waiter(key);
    assert_eq!(
        cancelled.next_request(key, At::new(0)),
        Ok(PollRequestStep::Request)
    );
    assert_eq!(cancelled.cancel(At::new(1)), Ok(PollRequestStep::Cancelled));
    assert!(matches!(
        cancelled.observe(watch.group_observation(nonce, &active)?, At::new(2)),
        Err(WaitError::Poll(ActionPollError::Terminal))
    ));
    let mut changed = waiter(key);
    assert_eq!(
        changed.next_request(key, At::new(0)),
        Ok(PollRequestStep::Request)
    );
    let other = watch.group_observation(ok(ScopeValue::new("other-watch")), &active)?;
    assert!(matches!(
        changed.observe(other, At::new(1)),
        Err(WaitError::WrongTask)
    ));
    assert!(changed.is_terminal());
    Ok(())
}

#[test]
fn wrong_group_spending_limit_and_unknown_status_never_complete() -> Result<()> {
    let watch = review::<GetGroup>(&[ID]).capacity(OTHER, 8);
    let nonce = ok(ScopeValue::new("another-watch"));
    let key = watch.group_task(nonce)?;
    let active = read("active")?;
    assert_eq!(
        watch
            .capacity(OTHER, 7)
            .group_observation(nonce, &active)
            .err(),
        Some(ContractError::Limit)
    );
    assert_eq!(
        watch
            .capacity(ID, 8)
            .group_observation(nonce, &active)
            .err(),
        Some(ContractError::Scope)
    );
    assert_eq!(
        review::<GetGroup>(&[OTHER])
            .capacity(OTHER, 8)
            .group_observation(nonce, &active)
            .err(),
        Some(ContractError::Scope)
    );
    assert_eq!(
        review::<alpha::GetServer>(&[ID])
            .capacity(OTHER, 8)
            .group_task(nonce)
            .err(),
        Some(ContractError::Intent)
    );
    for status in ["future_status", "scaling_failure", "deleting"] {
        let mut poll = waiter(key);
        assert_eq!(
            poll.next_request(key, At::new(0)),
            Ok(PollRequestStep::Request)
        );
        let result = poll.observe(watch.group_observation(nonce, &read(status)?)?, At::new(1));
        if status == "future_status" {
            assert!(matches!(
                result,
                Ok(ActionPollStep::Failed(TaskStop::Unknown))
            ));
        } else {
            assert!(matches!(
                result,
                Ok(ActionPollStep::Failed(TaskStop::Failed(_)))
            ));
        }
    }
    Ok(())
}
