use super::*;
use crate::workflow::WorkflowError;
use alloc::vec;

#[test]
fn mismatched_approval_and_remote_state_fail_before_authorization() {
    let risks = [
        Risk::Read,
        Risk::Mutation,
        Risk::Destructive,
        Risk::BillableRead,
        Risk::BillableMutation,
        Risk::BillableDestructive,
    ];
    for selected in risks {
        for approved in risks {
            let mut storage = PlanStorage::new();
            let plan = call(selected, Success::Json200).plan(decision(approved), &mut storage);
            assert_eq!(plan.is_ok(), selected == approved);
        }
    }
    for (remote, issue) in [
        (RemoteState::Unchecked, WorkflowError::Precondition),
        (RemoteState::NoChange, WorkflowError::NoChange),
        (RemoteState::Unsatisfied, WorkflowError::Precondition),
    ] {
        let mut request = call(Risk::Mutation, Success::Empty204);
        request.precondition = true;
        let confirmation = Decision::Confirm {
            approval: Approval::Mutation,
            remote,
            context: ok(PermitContext::new(b"context")),
            validity: ok(PermitValidity::new(AT(1), AT(10))),
        };
        assert!(
            matches!(request.plan(confirmation, &mut PlanStorage::new()), Err(PlanError::Workflow(error)) if error == issue)
        );
    }
}

#[test]
fn target_scope_method_and_body_policy_fail_closed() {
    let mut storage = PlanStorage::new();
    for target in [
        "/instance/v1/zones/fr-par-2/servers",
        "/instance/v2alpha1/zones/fr-par-1/servers",
        "/other/v1/zones/fr-par-1/servers",
    ] {
        let mut request = call(Risk::Read, Success::Json200);
        request.target = ok(RequestTarget::new(target));
        assert!(matches!(
            request.plan(Decision::Read, &mut storage),
            Err(PlanError::Endpoint(_))
        ));
    }
    let mut request = call(Risk::BillableRead, Success::Json200);
    request.destination = ok(Destination::control(route(), AccountScope::Unscoped));
    assert!(matches!(
        request.plan(decision(Risk::BillableRead), &mut storage),
        Err(PlanError::Workflow(WorkflowError::ScopeMismatch))
    ));
    let mut request = call(Risk::Read, Success::Json200);
    request.precondition = true;
    assert!(matches!(
        request.plan(Decision::Read, &mut storage),
        Err(PlanError::Workflow(WorkflowError::ConfirmationRequired))
    ));
    for (method, body, binary) in [
        (Method::Post, None, false),
        (Method::Get, Some(b"".as_slice()), false),
        (Method::Options, None, false),
        (Method::Patch, None, true),
        (Method::Post, Some(b""), true),
    ] {
        let mut request = call(Risk::Read, Success::Json200);
        request.method = method;
        request.body = body;
        request.binary = binary;
        assert!(matches!(
            request.plan(Decision::Read, &mut storage),
            Err(PlanError::Policy)
        ));
    }
    let bytes = vec![0; MAX_BODY_BYTES + 1];
    let mut request = call(Risk::Mutation, Success::Json200);
    request.body = Some(&bytes);
    assert!(matches!(
        request.plan(decision(Risk::Mutation), &mut storage),
        Err(PlanError::Limit)
    ));
}

#[test]
fn one_authorization_including_failed_or_abandoned_issuance() {
    for risk in [Risk::Read, Risk::BillableMutation] {
        let mut storage = PlanStorage::new();
        let mut plan = ok(call(risk, Success::Json200).plan(decision(risk), &mut storage));
        let handle = ok(plan.authorize(AT(1)));
        assert_eq!(handle.delivery(), Delivery::Unattempted);
        assert!(matches!(
            plan.authorize(AT(2)),
            Err(PlanError::Authorization(
                ExecutionPermitError::AuthorityAlreadyMinted
            ))
        ));
    }
    let mut storage = PlanStorage::new();
    let mut plan =
        ok(call(Risk::Mutation, Success::Empty204).plan(decision(Risk::Mutation), &mut storage));
    assert!(matches!(
        plan.authorize(AT(10)),
        Err(PlanError::Authorization(ExecutionPermitError::Expired))
    ));
    assert!(matches!(
        plan.authorize(AT(2)),
        Err(PlanError::Authorization(
            ExecutionPermitError::AuthorityAlreadyMinted
        ))
    ));
}

#[test]
fn mismatched_client_and_failed_transport_do_not_restore_the_reservation() {
    for mismatch in [true, false] {
        let transport = MockTransport::new(&[]).with_endpoint(destination().identity());
        let scope = if mismatch {
            AccountScope::Project(ok(ProjectId::new(PROJECT)))
        } else {
            account()
        };
        let client = ok(ControlClient::with_trusted_transport(
            route(),
            scope,
            transport,
        ));
        let mut storage = PlanStorage::new();
        let mut plan =
            ok(call(Risk::Mutation, Success::Empty204)
                .plan(decision(Risk::Mutation), &mut storage));
        let mut run = ok(plan.authorize(AT(1)));
        let mut body = [1; 128];
        let mut headers = [1; 128];
        let Some(error) = run
            .execute_blocking(&client, &|| AT(2), WALL, &mut body, &mut headers)
            .err()
        else {
            unreachable!("unexpected success")
        };
        assert_eq!(error.delivery_phase(), DeliveryPhase::NotSent);
        assert_eq!(matches!(error, ExecuteError::Destination), mismatch);
        assert_eq!(run.delivery(), Delivery::Failed(DeliveryPhase::NotSent));
        assert_eq!(
            run.reconcile(Resolution::NotApplied),
            Err(ExecutionPermitError::ReconciliationRequired)
        );
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        assert!(matches!(
            run.execute_blocking(&client, &|| AT(2), WALL, &mut body, &mut headers),
            Err(ExecuteError::Authorization(ExecutionPermitError::Spent))
        ));
    }
}
