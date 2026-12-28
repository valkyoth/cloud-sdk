use super::wire::{Local, Reply, Wire, ready};
use super::*;
use core::cell::Cell;

fn fail(permit: &mut Permit<'_>, phase: DeliveryPhase, now: u64) {
    let wire = Local(Wire::new(b"body", Reply::Failure(phase)), Cell::new(0));
    let mut body = [1; 128];
    let mut headers = [1; 128];
    let attempt = ok(permit.begin(time(now)));
    let failed = ready(attempt.execute_local_async(&|| time(now), &wire, &mut body, &mut headers));
    assert!(matches!(
        failed.err().as_ref().map(PermitExecutionError::execution),
        Some(PreparedExecutionError::Transport(_))
    ));
    assert_eq!(wire.0.calls(), 1);
    assert_eq!(permit.delivery(), Delivery::Failed(phase));
    assert!(body.iter().chain(&headers).all(|b| *b == 0));
}

#[test]
fn not_sent_requires_explicit_generation_bound_recovery() {
    let policy = mutation().with_replay(ReplayPolicy::RecoverNotSent);
    let confirmation =
        intent(Approval::Mutation).with_replay(Replay::NotSent(ok(AttemptBudget::new(2))));
    let mut storage = [0; 2048];
    let mut plan = plan(policy, b"body", confirmation, &mut storage);
    let mut permit = ok(plan.authorize(time(10)));
    fail(&mut permit, DeliveryPhase::NotSent, 11);
    assert_eq!(permit.state(), PermitState::Recoverable);
    assert_eq!(
        permit.begin(time(12)).err(),
        Some(ExecutionPermitError::RecoveryRequired)
    );
    assert!(permit.reconciliation().is_err());
    ok(permit.recover_not_sent(time(12)));
    assert_eq!(permit.state(), PermitState::Ready);
    assert_eq!(
        permit.recover_not_sent(time(12)),
        Err(ExecutionPermitError::RecoveryRequired)
    );
    fail(&mut permit, DeliveryPhase::NotSent, 13);
    assert_eq!(permit.state(), PermitState::Spent);
    assert_eq!(
        permit.begin(time(14)).err(),
        Some(ExecutionPermitError::Spent)
    );
    assert_eq!(
        permit.recover_not_sent(time(14)),
        Err(ExecutionPermitError::RecoveryRequired)
    );
}

#[test]
fn uncertain_attempt_requires_its_exact_reconciliation_key_and_budget() {
    for phase in [DeliveryPhase::PossiblySent, DeliveryPhase::ResponseStarted] {
        let policy = mutation().with_replay(ReplayPolicy::ReconcileThenRetry);
        let id = key(&[1; 16]);
        let confirmation = intent(Approval::Mutation)
            .with_replay(Replay::Reconciled(ok(AttemptBudget::new(2)), id));
        let mut storage = [0; 2048];
        let mut plan = plan(policy, b"body", confirmation, &mut storage);
        let mut permit = ok(plan.authorize(time(10)));
        fail(&mut permit, phase, 11);
        assert_eq!(permit.state(), PermitState::PendingReconciliation);
        assert_eq!(
            permit.recover_not_sent(time(12)),
            Err(ExecutionPermitError::RecoveryRequired)
        );
        assert_eq!(
            permit.begin(time(12)).err(),
            Some(ExecutionPermitError::ReconciliationRequired)
        );
        assert_eq!(
            ok(permit.reconciliation()).rearm_not_applied(key(&[2; 16]), time(13)),
            Err(ExecutionPermitError::IdempotencyMismatch)
        );
        assert_eq!(permit.state(), PermitState::PendingReconciliation);
        ok(ok(permit.reconciliation()).rearm_not_applied(id, time(14)));
        assert_eq!(
            permit.delivery(),
            Delivery::Reconciled(Resolution::NotApplied)
        );
        assert!(permit.reconciliation().is_err());
        assert_eq!(permit.state(), PermitState::Ready);
        fail(&mut permit, phase, 15);
        assert_eq!(
            ok(permit.reconciliation()).rearm_not_applied(id, time(16)),
            Err(ExecutionPermitError::Spent)
        );
        assert_eq!(permit.state(), PermitState::Spent);
        ok(permit.reconciliation()).resolve(Resolution::NotApplied);
        assert_eq!(
            permit.begin(time(17)).err(),
            Some(ExecutionPermitError::Spent)
        );
    }
}

#[test]
fn no_repetition_by_default_and_recovery_cannot_outlive_review() {
    for replay in [false, true] {
        let policy = mutation().with_replay(ReplayPolicy::RecoverNotSent);
        let confirmation = if replay {
            intent(Approval::Mutation).with_replay(Replay::NotSent(ok(AttemptBudget::new(2))))
        } else {
            intent(Approval::Mutation)
        };
        let mut storage = [0; 2048];
        let mut plan = plan(policy, b"body", confirmation, &mut storage);
        let mut permit = ok(plan.authorize(time(10)));
        fail(&mut permit, DeliveryPhase::NotSent, 11);
        let error = if replay {
            ExecutionPermitError::Expired
        } else {
            ExecutionPermitError::RecoveryRequired
        };
        assert_eq!(permit.recover_not_sent(time(20)), Err(error));
        assert_eq!(permit.state(), PermitState::Spent);
    }
    let mut storage = [0; 2048];
    let mut plan = plan(
        mutation(),
        b"body",
        intent(Approval::Mutation),
        &mut storage,
    );
    let mut permit = ok(plan.authorize(time(11)));
    fail(&mut permit, DeliveryPhase::PossiblySent, 11);
    assert_eq!(
        ok(permit.reconciliation()).rearm_not_applied(key(&[1; 16]), time(12)),
        Err(ExecutionPermitError::ReplayForbidden)
    );
    ok(permit.reconciliation()).resolve(Resolution::Applied);
    assert_eq!(permit.state(), PermitState::Spent);
}

#[test]
fn combined_and_destructive_authorities_keep_original_budget_and_expiry() {
    for (cost_intent, approval) in [
        (CostIntent::NoKnownCost, Approval::Destructive),
        (
            CostIntent::MayIncurCost,
            Approval::BillableDestructive(cost()),
        ),
    ] {
        let descriptor = policy(OperationImpact::Destructive, cost_intent)
            .with_replay(ReplayPolicy::ReconcileThenRetry);
        let id = key(&[9; 16]);
        let confirmation =
            intent(approval).with_replay(Replay::Reconciled(ok(AttemptBudget::new(3)), id));
        let mut bytes = [0; 2048];
        let mut reviewed = plan(descriptor, b"body", confirmation, &mut bytes);
        let mut permit = ok(reviewed.authorize(time(10)));
        fail(&mut permit, DeliveryPhase::NotSent, 11);
        ok(permit.recover_not_sent(time(12)));
        fail(&mut permit, DeliveryPhase::ResponseStarted, 13);
        ok(ok(permit.reconciliation()).rearm_not_applied(id, time(14)));
        let attempt = ok(permit.begin(time(15)));
        let wire = Wire::new(b"body", Reply::Success);
        let mut body = [7; 128];
        let mut headers = [7; 128];
        let rejected = attempt.execute_blocking(&|| time(20), &wire, &mut body, &mut headers);
        assert!(matches!(
            rejected.err().as_ref().map(PermitExecutionError::execution),
            Some(PreparedExecutionError::AuthorizationInvalid(
                ExecutionPermitError::Expired
            ))
        ));
        assert_eq!(wire.calls(), 0);
        assert_eq!(permit.state(), PermitState::Spent);
        assert_eq!(permit.delivery(), Delivery::Failed(DeliveryPhase::NotSent));
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
    }
}
