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

fn read(status: &str) -> Result<ControlResponse<GetInstance>> {
    Ok(get(
        GetInstance::request(DB)?,
        &format!("instances/{DB}"),
        &instance().replace("ready", status),
    ))
}

#[test]
fn readiness_is_bounded_and_not_a_mutation_acknowledgement() -> Result<()> {
    let request = GetInstance::request(DB)?;
    let selection = ok(ScopeValue::new("one-resize"));
    let key = request.rdb_task(project(), Region::FrPar, selection)?;
    let mut watch = waiter(key);
    assert_eq!(
        watch.next_request(key, At::new(0)),
        Ok(PollRequestStep::Request)
    );
    let observation =
        request.rdb_observation(project(), Region::FrPar, selection, &read("configuring")?)?;
    assert!(
        matches!(watch.observe(observation,At::new(1)),Ok(ActionPollStep::Delay(d)) if d==Delay::new(2))
    );
    assert_eq!(
        watch.next_request(key, At::new(2)),
        Ok(PollRequestStep::Delay(Delay::new(1)))
    );
    assert_eq!(
        watch.next_request(key, At::new(3)),
        Ok(PollRequestStep::Request)
    );
    let observation =
        request.rdb_observation(project(), Region::FrPar, selection, &read("ready")?)?;
    assert!(matches!(
        watch.observe(observation, At::new(4)),
        Ok(ActionPollStep::Complete)
    ));
    let mut other = waiter(key);
    assert_eq!(
        other.next_request(key, At::new(0)),
        Ok(PollRequestStep::Request)
    );
    let changed = request.rdb_observation(
        project(),
        Region::FrPar,
        ok(ScopeValue::new("new-cost")),
        &read("ready")?,
    )?;
    assert!(matches!(
        other.observe(changed, At::new(1)),
        Err(WaitError::WrongTask)
    ));
    assert!(other.is_terminal());
    let mut cancelled = waiter(key);
    assert_eq!(cancelled.cancel(At::new(0)), Ok(PollRequestStep::Cancelled));
    Ok(())
}

#[test]
fn unknown_locked_deleting_or_substituted_resources_never_complete() -> Result<()> {
    let selection = ok(ScopeValue::new("one-restart"));
    let request = GetInstance::request(DB)?;
    let key = request.rdb_task(project(), Region::FrPar, selection)?;
    for status in ["future", "locked", "deleting", "error"] {
        let mut watch = waiter(key);
        assert_eq!(
            watch.next_request(key, At::new(0)),
            Ok(PollRequestStep::Request)
        );
        let observation =
            request.rdb_observation(project(), Region::FrPar, selection, &read(status)?)?;
        let result = watch.observe(observation, At::new(1));
        assert!(matches!(
            (status, result),
            ("future", Ok(ActionPollStep::Failed(TaskStop::Unknown)))
                | (
                    "locked",
                    Ok(ActionPollStep::Failed(TaskStop::WaitingForInput))
                )
                | (
                    "deleting" | "error",
                    Ok(ActionPollStep::Failed(TaskStop::Failed(_)))
                )
        ));
    }
    let reply = read("ready")?;
    assert_eq!(
        request
            .rdb_observation(project(), Region::NlAms, selection, &reply)
            .err(),
        Some(ContractError::Scope)
    );
    assert_eq!(
        GetInstance::request(OTHER)?
            .rdb_observation(project(), Region::FrPar, selection, &reply)
            .err(),
        Some(ContractError::Scope)
    );
    assert_eq!(
        request
            .rdb_task(AccountScope::Unscoped, Region::FrPar, selection)
            .err(),
        Some(ContractError::Scope)
    );
    Ok(())
}

#[test]
fn child_watches_bind_source_identity_not_restore_destination() -> Result<()> {
    let mut keys = alloc::vec::Vec::new();
    let region = Region::FrPar;
    let selection = ok(ScopeValue::new("backup-source"));
    let req = GetDatabaseBackup::request(BACKUP)?;
    let reply = get(
        GetDatabaseBackup::request(BACKUP)?,
        &format!("backups/{BACKUP}"),
        &backup(),
    );
    keys.push(req.rdb_task(project(), region, selection)?);
    req.rdb_observation(project(), region, selection, &reply, id(DB), "shop")?;
    for (instance, database) in [(OTHER, "shop"), (DB, "staging")] {
        assert_eq!(
            req.rdb_observation(project(), region, selection, &reply, id(instance), database)
                .err(),
            Some(ContractError::Scope)
        );
    }
    let req = GetReadReplica::request(REPLICA)?;
    let reply = get(
        GetReadReplica::request(REPLICA)?,
        &format!("read-replicas/{REPLICA}"),
        &replica(),
    );
    keys.push(req.rdb_task(project(), region, selection)?);
    req.rdb_observation(project(), region, selection, &reply, id(DB))?;
    assert_eq!(
        req.rdb_observation(project(), region, selection, &reply, id(OTHER))
            .err(),
        Some(ContractError::Scope)
    );
    let req = GetSnapshot::request(SNAPSHOT)?;
    let reply = get(
        GetSnapshot::request(SNAPSHOT)?,
        &format!("snapshots/{SNAPSHOT}"),
        &snapshot(),
    );
    keys.push(req.rdb_task(project(), region, selection)?);
    req.rdb_observation(project(), region, selection, &reply, id(DB))?;
    let req = GetInstanceLog::request(LOG)?;
    let reply = get(
        GetInstanceLog::request(LOG)?,
        &format!("logs/{LOG}"),
        &log(),
    );
    let key = req.rdb_task(project(), region, selection)?;
    assert!(!keys.contains(&key));
    req.rdb_observation(project(), region, selection, &reply)?;
    Ok(())
}
