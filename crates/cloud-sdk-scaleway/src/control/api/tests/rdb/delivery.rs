//! Fail closed before dispatch and reconcile a spent attempt after it.
use super::*;
use crate::control::execute::{Delivery, Resolution};
use cloud_sdk::transport::{DeliveryClassified, DeliveryPhase};

#[test]
fn promotion_requires_live_precondition_and_full_cost_review() -> Result<()> {
    let request = PromoteReadReplica::request(REPLICA)?;
    let evidence = review(&request, RdbChange::Promote)
        .evidence(replica_state())
        .interruption()
        .network_change()
        .privileges();
    let cx = approved(&evidence);
    let client = cx.client::<PromoteReadReplica>(&[]);
    let prepared = client.prepare(&request, cx.intent)?;
    for risk in [
        Risk::Read,
        Risk::Mutation,
        Risk::Destructive,
        Risk::BillableMutation,
        Risk::BillableRead,
    ] {
        assert!(
            prepared
                .review(decision(risk), &mut PlanStorage::new())
                .is_err()
        );
    }
    for remote in [
        RemoteState::Unchecked,
        RemoteState::Unsatisfied,
        RemoteState::NoChange,
    ] {
        let Decision::Confirm {
            approval,
            context,
            validity,
            ..
        } = decision(Risk::BillableDestructive)
        else {
            return Err(ContractError::Intent);
        };
        assert!(
            prepared
                .review(
                    Decision::Confirm {
                        approval,
                        context,
                        validity,
                        remote
                    },
                    &mut PlanStorage::new()
                )
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn cancelled_restore_requires_independent_observation_and_no_replay() -> Result<()> {
    let request = RestoreDatabaseBackup::request(BACKUP, OTHER)?
        .with(RestoreDatabaseBackup::DATABASE_NAME, "staging")?;
    let evidence = review(&request, RdbChange::Restore)
        .evidence(restore())
        .retention(time(END), None)
        .privileges()
        .interruption();
    let cx = approved(&evidence);
    let client = cx.client::<RestoreDatabaseBackup>(&[]);
    let prepared = client.prepare(&request, cx.intent)?;
    for local in [true, false] {
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(Risk::BillableDestructive), &mut storage));
        let mut run = ok(plan.authorize(CLOCK()));
        let mut body = [1; 128];
        let mut headers = [1; 128];
        if local {
            drop(run.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        } else {
            drop(run.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        }
        assert_eq!(
            run.delivery(),
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        // Simulate an independent observation of a changed target, not a
        // conclusion inferred from the source backup's "ready" status.
        ok(run.reconcile(Resolution::Partial));
        assert_eq!(run.delivery(), Delivery::Reconciled(Resolution::Partial));
        assert!(run.reconcile(Resolution::Applied).is_err());
        assert!(
            run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
        assert!(plan.authorize(CLOCK()).is_err());
    }
    Ok(())
}

// The independent positive fixtures assert the exact bytes separately.
pub(super) fn rejected<O: Operation>(
    request: &Record<'_, O>,
    evidence: &RdbReview<'_>,
    bad: &str,
) -> Result<()> {
    rejected_redacting(request, evidence, bad, bad)
}

pub(super) fn rejected_redacting<O: Operation>(
    request: &Record<'_, O>,
    evidence: &RdbReview<'_>,
    bad: &str,
    redacted: &str,
) -> Result<()> {
    let cx = approved(evidence);
    let origin = cx.client::<O>(&[]);
    let prepared = origin.prepare(request, cx.intent)?;
    prepared.inspect(|method, path, input| {
        let headers = [
            RequestHeader::accept(MediaType::JSON),
            RequestHeader::content_type(ContentType::JSON),
        ];
        let expected = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
            .with_body(input.unwrap_or_default())
            .with_headers(ok(RequestHeaders::new(&headers)));
        let fixture = ResponseFixture::success(ok(FixtureBody::new(bad.as_bytes())))
            .with_content_type("application/json");
        let exchanges = [MockExchange::new(expected, fixture)];
        let client = cx.client::<O>(&exchanges);
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
        let mut run = ok(plan.authorize(CLOCK()));
        let mut body = [1; 4096];
        let mut headers = [1; 1024];
        let Err(error) = run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
        else {
            unreachable!("unexpected accepted write response: {}", O::ID);
        };
        assert!(matches!(error, CallError::Decode(_)), "{}", O::ID);
        assert_eq!(error.delivery_phase(), DeliveryPhase::ResponseStarted);
        assert_eq!(run.delivery(), Delivery::Checked);
        assert!(!format!("{error:?}").contains(redacted));
        assert!(client.transport.is_complete());
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        assert!(
            run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
    })
}

#[test]
fn secret_echo_unapproved_admin_and_changed_grants_fail_after_dispatch() -> Result<()> {
    let password = sample_password(9);
    let update = UpdateUser::request(DB, "alice")?.with(UpdateUser::PASSWORD, &password)?;
    let reviewed = review(&update, RdbChange::Credentials).evidence(alice(false, true));
    for bad in [
        user().replace("alice", "bob"),
        user().replace("false", "true"),
        user().replace(
            "false",
            &format!(r#"false,"extra":{{"password":"{password}"}}"#),
        ),
    ] {
        rejected_redacting(&update, &reviewed, &bad, &password)?;
    }
    let grant = SetPrivilege::request(DB, "shop", "alice", "readonly")?;
    let reviewed = review(&grant, RdbChange::Grant).privileges();
    for bad in [
        privilege().replace("readonly", "all"),
        privilege().replace("shop", "other"),
    ] {
        rejected(&grant, &reviewed, &bad)?;
    }
    Ok(())
}

#[test]
fn substituted_backup_replica_or_clone_is_not_the_reviewed_resource() -> Result<()> {
    let req = RestoreDatabaseBackup::request(BACKUP, OTHER)?
        .with(RestoreDatabaseBackup::DATABASE_NAME, "staging")?;
    let reviewed = review(&req, RdbChange::Restore)
        .evidence(restore())
        .retention(time(END), None)
        .privileges()
        .interruption();
    for bad in [
        backup().replace(DB, OTHER),
        backup().replace("shop", "staging"),
        backup().replace(BACKUP, SNAPSHOT),
        backup().replace(DOWNLOAD, "http://example.test/"),
        String::from("not an archive or JSON"),
    ] {
        rejected(&req, &reviewed, &bad)?;
    }
    let req = ResetReadReplica::request(REPLICA)?;
    let reviewed = review(&req, RdbChange::Reset)
        .evidence(replica_state())
        .retention(time(END), None)
        .interruption();
    for bad in [
        replica().replace(ENDPOINT, OTHER_ENDPOINT),
        replica().replace(DB, OTHER),
    ] {
        rejected(&req, &reviewed, &bad)?;
    }
    let req = CloneInstance::request(DB, "orders")?;
    let reviewed = review(&req, RdbChange::Duplicate)
        .privileges()
        .network_change();
    rejected(&req, &reviewed, &instance())?;
    rejected(
        &req,
        &reviewed,
        &instance().replace(DB, OTHER).replace(PROJECT, ORG),
    )?;
    Ok(())
}
