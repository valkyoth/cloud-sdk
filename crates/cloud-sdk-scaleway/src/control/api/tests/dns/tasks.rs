use super::*;
use crate::workflow::{TaskKey, TaskStop, TaskWaiter, WaitError};
use cloud_sdk::action_polling::{
    ActionPollLimits, ActionPollStep, ExponentialBackoff, PollRequestStep, ProgressPolicy,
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

use reg::ListTasks as List;

fn result(item: &str) -> Result<ControlResponse<List>> {
    Ok(read(
        List::request()?.with(List::PROJECT_ID, PROJECT)?,
        &format!("tasks?project_id={PROJECT}"),
        &page("tasks", item),
    ))
}

#[test]
fn task_filters_repeat_and_observation_never_replays_an_order() -> Result<()> {
    let q = List::request()?
        .with(List::PROJECT_ID, PROJECT)?
        .with(List::DOMAIN, NAME)?
        .with(List::TYPES, &["renew_domain", "create_domain"])?
        .with(List::STATUSES, &["pending", "success"])?;
    let pending = read(
        q,
        &format!(
            "tasks?project_id={PROJECT}&domain={NAME}&types=renew_domain&types=create_domain&statuses=pending&statuses=success"
        ),
        &page("tasks", &task("pending")),
    );
    let names = [NAME];
    let request = reg::RenewDomains::request(&names, 2, false)?;
    let offers = [DnsOffer::new(NAME, DnsChange::Renew, 100).years(1, 5)];
    let review = priced(review(&request, DnsChange::Renew), &offers);
    let nonce = ok(ScopeValue::new("one-selection"));
    let key = review.dns_task(id(TASK), nonce)?;
    let mut poll = waiter(key);
    assert_eq!(
        poll.next_request(key, At::new(0)),
        Ok(PollRequestStep::Request)
    );
    let observation = review
        .dns_observation(id(TASK), nonce, &pending)?
        .ok_or(ContractError::Missing)?;
    assert!(
        matches!(poll.observe(observation,At::new(1)),Ok(ActionPollStep::Delay(d)) if d==Delay::new(2))
    );
    assert_eq!(
        poll.next_request(key, At::new(2)),
        Ok(PollRequestStep::Delay(Delay::new(1)))
    );
    assert_eq!(
        poll.next_request(key, At::new(3)),
        Ok(PollRequestStep::Request)
    );
    let done = result(&task("success"))?;
    let success = review
        .dns_observation(id(TASK), nonce, &done)?
        .ok_or(ContractError::Missing)?;
    assert!(matches!(
        poll.observe(success, At::new(4)),
        Ok(ActionPollStep::Complete)
    ));
    assert!(poll.is_terminal());
    assert!(review.dns_observation(id(OTHER), nonce, &done)?.is_none());
    let mut other = waiter(key);
    assert_eq!(
        other.next_request(key, At::new(0)),
        Ok(PollRequestStep::Request)
    );
    let changed = review
        .dns_observation(id(TASK), ok(ScopeValue::new("another-order")), &done)?
        .ok_or(ContractError::Missing)?;
    assert!(matches!(
        other.observe(changed, At::new(1)),
        Err(WaitError::WrongTask)
    ));
    Ok(())
}

#[test]
fn payment_pending_unknown_and_wrong_kind_are_not_completion() -> Result<()> {
    let names = [NAME];
    let request = reg::RenewDomains::request(&names, 2, false)?;
    let offers = [DnsOffer::new(NAME, DnsChange::Renew, 100).years(1, 5)];
    let watch = priced(review(&request, DnsChange::Renew), &offers);
    let nonce = ok(ScopeValue::new("order-selection"));
    let key = watch.dns_task(id(TASK), nonce)?;
    for status in ["waiting_payment", "future_status", "error"] {
        let mut poll = waiter(key);
        assert_eq!(
            poll.next_request(key, At::new(0)),
            Ok(PollRequestStep::Request)
        );
        let page = result(&task(status))?;
        let observation = watch
            .dns_observation(id(TASK), nonce, &page)?
            .ok_or(ContractError::Missing)?;
        let step = poll.observe(observation, At::new(1));
        match status {
            "waiting_payment" => assert!(matches!(
                step,
                Ok(ActionPollStep::Failed(TaskStop::WaitingForInput))
            )),
            "error" => assert!(matches!(
                step,
                Ok(ActionPollStep::Failed(TaskStop::Failed(_)))
            )),
            _ => assert!(matches!(
                step,
                Ok(ActionPollStep::Failed(TaskStop::Unknown))
            )),
        }
        assert!(poll.is_terminal());
    }
    for other in [
        task("success").replace("renew_domain", "transfer_domain"),
        task("success").replace(NAME, SUB),
    ] {
        let page = result(&other)?;
        assert_eq!(
            watch.dns_observation(id(TASK), nonce, &page).err(),
            Some(ContractError::Scope)
        );
    }
    assert!(
        review(&request, DnsChange::Renew)
            .dns_task(id(TASK), nonce)
            .is_err()
    );
    Ok(())
}
