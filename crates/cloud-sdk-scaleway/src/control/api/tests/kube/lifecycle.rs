use super::*;
use crate::workflow::{
    OperationPolicy, TaskKey, TaskObservation, TaskStop, TaskWaiter, WorkflowKey, WorkflowScope,
};
use cloud_sdk::action_polling::{
    ActionPollLimits, ActionPollStep, ExponentialBackoff, PollRequestStep, ProgressPolicy,
};
use cloud_sdk::async_resource::{AsyncResourceId, AsyncResourceText};
use cloud_sdk::authentication::ScopeValue;
use cloud_sdk::operation::{
    CostIntent, OperationImpact, OperationMetadata, RequestIdPolicy, RequestSemantics,
    RetryEligibility,
};
use cloud_sdk::retry::{MonotonicDuration as Duration, MonotonicInstant as Instant};

fn worker<O: Operation>() -> KubeReview<'static> {
    review::<O>().pool(id(POOL)).node(id(NODE))
}

fn node() -> String {
    format!(
        r#"{{"id":"{NODE}","cluster_id":"{CLUSTER}","pool_id":"{POOL}","name":"worker-1","region":"fr-par","status":"ready"}}"#
    )
}

#[test]
fn node_membership_drain_reboot_and_replace() -> Result<()> {
    let path = format!("{ROOT}/clusters/{CLUSTER}/nodes");
    let list = approved(&review::<ListNodes>().pool(id(POOL))).exchange(
        ListNodes::request(CLUSTER)?
            .with(ListNodes::POOL_ID, POOL)?
            .with(ListNodes::PAGE_SIZE, 1)?
            .with(ListNodes::NAME, "work")?,
        Method::Get,
        &format!("{path}?pool_id={POOL}&page_size=1&name=work"),
        None,
        &page("nodes", &node()),
    );
    assert_eq!(list.page().and_then(Page::total), Some(1));
    let path = format!("{ROOT}/nodes/{NODE}");
    let read = approved(&worker::<GetNode>()).exchange(
        GetNode::request(NODE)?,
        Method::Get,
        &path,
        None,
        &node(),
    );
    assert_eq!(KubeState::node(&read.data()?)?, KubeState::Ready);
    let reboot = approved(&worker::<RebootNode>().disruption()).exchange(
        RebootNode::request(NODE)?,
        Method::Post,
        &format!("{path}/reboot"),
        Some("{}"),
        &node().replace("ready", "rebooting"),
    );
    assert_eq!(KubeState::node(&reboot.data()?)?, KubeState::Pending);
    let replace = approved(&worker::<ReplaceNode>().disruption()).exchange(
        ReplaceNode::request(NODE)?,
        Method::Post,
        &format!("{path}/replace"),
        Some("{}"),
        &node().replace("ready", "registering"),
    );
    assert_eq!(KubeState::node(&replace.data()?)?, KubeState::Pending);
    let failed = approved(&worker::<GetNode>()).exchange(
        GetNode::request(NODE)?,
        Method::Get,
        &path,
        None,
        &node().replace("ready", "creation_error"),
    );
    assert_eq!(KubeState::node(&failed.data()?)?, KubeState::Failed);
    let deleted = approved(&worker::<DeleteNode>().disruption()).exchange(
        DeleteNode::request(NODE, false)?,
        Method::Delete,
        &format!("{path}?skip_drain=false"),
        None,
        &node().replace("ready", "deleted"),
    );
    assert_eq!(KubeState::node(&deleted.data()?)?, KubeState::Deleted);
    approved(&worker::<DeleteNode>().disruption())
        .rejects(&DeleteNode::request(NODE, true)?, ContractError::Intent);
    for wrong in [
        node().replace(POOL, NETWORK),
        node().replace(CLUSTER, NETWORK),
        node().replace(NODE, NETWORK),
    ] {
        approved(&worker::<GetNode>()).rejects_body(&GetNode::request(NODE)?, &path, &wrong);
    }
    Ok(())
}

#[test]
fn cancelled_upgrade_blocks_replay_after_partial_reconciliation() -> Result<()> {
    use crate::control::execute::{Delivery, Resolution};
    use cloud_sdk::transport::DeliveryPhase;
    let shapes = [KubePool::new(Zone::FrPar1, TYPE, 3)];
    let r = review::<UpgradeCluster>()
        .offer("kapsule", 150, 0)
        .pools(&shapes)
        .disruption()
        .upgrade("1.31.2", true)
        .release("1.32.0", "cilium");
    let case = approved(&r);
    let request = UpgradeCluster::request(CLUSTER, "1.32.0", true)?;
    for local in [false, true] {
        let client = case.client::<UpgradeCluster>(&[]);
        let prepared = client.prepare(&request, case.intent)?;
        let mut storage = PlanStorage::new();
        for wrong in [Risk::Mutation, Risk::BillableMutation, Risk::Destructive] {
            assert!(prepared.review(decision(wrong), &mut storage).is_err());
        }
        let mut plan = ok(prepared.review(decision(Risk::BillableDestructive), &mut storage));
        let mut run = ok(plan.authorize(CLOCK()));
        let mut body = [1; 512];
        let mut headers = [1; 512];
        if local {
            drop(run.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        } else {
            drop(run.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        }
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        assert_eq!(
            run.delivery(),
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        ok(run.reconcile(Resolution::Partial));
        assert_eq!(run.delivery(), Delivery::Reconciled(Resolution::Partial));
        assert!(
            run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
        assert!(client.transport.is_complete());
    }
    Ok(())
}

fn task_key() -> TaskKey<'static> {
    let client = cx().client::<UpgradeCluster>(&[]);
    let destination = client.destination();
    let metadata = ok(OperationMetadata::new(
        OperationImpact::Destructive,
        RequestSemantics::NonIdempotent,
        RetryEligibility::Never,
        CostIntent::MayIncurCost,
        RequestIdPolicy::Discard,
    ));
    let operation = OperationPolicy::new(
        destination.service(),
        cloud_sdk::operation_id!("k8s_v1_api_upgrade_cluster"),
        Method::Post,
        metadata,
    )
    .require_remote_check();
    let scope = ok(WorkflowScope::from_destination(destination));
    TaskKey::new(
        WorkflowKey::new(operation, scope, ok(ScopeValue::new("fr-par-upgrade-1"))),
        ok(AsyncResourceId::new(CLUSTER)),
        ok(AsyncResourceText::new("upgrade")),
    )
}

fn worker_pool(value: &str) -> Result<ControlResponse<GetPool>> {
    Ok(approved(&review::<GetPool>().pool(id(POOL))).exchange(
        GetPool::request(POOL)?,
        Method::Get,
        &format!("{ROOT}/pools/{POOL}"),
        None,
        value,
    ))
}

#[test]
fn check_all_pools_before_declaring_success() -> Result<()> {
    let control = cx().exchange(
        GetCluster::request(CLUSTER)?,
        Method::Get,
        &format!("{ROOT}/clusters/{CLUSTER}"),
        None,
        &cluster(),
    );
    let control = control.data()?;
    let old = worker_pool(&pool().replace("1.31.2", "1.31.1"))?;
    let failed = worker_pool(&pool().replace("ready", "warning"))?;
    let error = worker_pool(&pool().replace(
        "\"status\"",
        r#""error_message":"allocation interrupted","status""#,
    ))?;
    let ready = worker_pool(&pool())?;
    let states = |items: &[View<'_, Pool>]| {
        KubeState::rollout(id(CLUSTER), "1.31.2", &control, &[id(POOL)], items)
    };
    assert_eq!(states(&[]), Err(ContractError::Scope));
    assert_eq!(states(&[ready.data()?])?, KubeState::Ready);
    assert_eq!(states(&[error.data()?])?, KubeState::Failed);
    assert_eq!(
        KubeState::rollout(
            id(CLUSTER),
            "1.31.2",
            &control,
            &[id(POOL), id(NETWORK)],
            &[old.data()?, old.data()?]
        ),
        Err(ContractError::Duplicate)
    );
    let limits = ok(ActionPollLimits::new(
        3,
        Duration::new(4),
        Duration::new(7),
        Duration::new(10),
    ));
    let backoff = ok(ExponentialBackoff::new(
        Duration::new(2),
        Duration::new(4),
        2,
    ));
    let key = task_key();
    let mut waiter = TaskWaiter::new(
        key,
        limits,
        ProgressPolicy::Nondecreasing,
        Instant::new(0),
        backoff,
    );
    for (time, item) in [(0, old.data()?), (3, failed.data()?)] {
        assert_eq!(
            waiter.next_request(key, Instant::new(time)),
            Ok(PollRequestStep::Request)
        );
        let state = states(&[item])?;
        let report = ok(TaskObservation::new(key, state.task(false), &[]));
        let step = ok(waiter.observe(report, Instant::new(time)));
        if time == 0 {
            assert!(matches!(step, ActionPollStep::Delay(_)))
        } else {
            assert!(matches!(step, ActionPollStep::Failed(TaskStop::Failed(_))))
        }
    }
    assert!(waiter.is_terminal());
    Ok(())
}
