use super::*;
use cloud_sdk_sanitization::SecretBuffer;

fn rotate(source: &ControlResponse<GetMailbox>) -> Change<'_> {
    Change::UpdateMailbox {
        mailbox: source,
        renewal: None,
        replace_password: true,
    }
}

#[test]
fn password_storage_is_bound_even_inside_a_batch_and_scrubbed_by_its_owner() -> Result<()> {
    let source = get_box("ready")?;
    let domain = get_domain("ready", 1)?;
    let listing = accounts::inventory()?;
    let mut buffer = *b"fixture-only";
    {
        let guard = SecretBuffer::new(&mut buffer);
        let value = ok(core::str::from_utf8(guard.as_slice()));
        let update = UpdateMailbox::request(BOX)?.with(UpdateMailbox::NEW_PASSWORD, value)?;
        let approval = review(&update, rotate(&source));
        let case = approved(&approval);
        assert_eq!(format!("{update:?}"), "Record([redacted])");
        case.rejects(
            &UpdateMailbox::request(BOX)?.with(UpdateMailbox::NEW_PASSWORD, "fixture-only")?,
            ContractError::Intent,
        );
        let entry = accounts::parameters("admin", value)?;
        let params = [&entry];
        let batch = BatchCreateMailboxes::request(&params, DOMAIN, "monthly")?;
        let evidence = review(&batch, accounts::provision(&domain, &listing));
        let job = approved(&evidence);
        let client = job.client::<BatchCreateMailboxes>(&[]);
        let prepared = client.prepare(&batch, job.intent)?;
        prepared.inspect(|_, _, body| assert!(body.is_some()))?;
        assert_eq!(format!("{batch:?}"), "Record([redacted])");
        let replacement = accounts::parameters("admin", "fixture-only")?;
        job.rejects(
            &BatchCreateMailboxes::request(&[&replacement], DOMAIN, "monthly")?,
            ContractError::Intent,
        );
        let extra = accounts::parameters("team", value)?;
        job.rejects(
            &BatchCreateMailboxes::request(&[&entry, &extra], DOMAIN, "monthly")?,
            ContractError::Intent,
        );
        let echo =
            mailbox(BOX, "ops", "ready").replacen('{', r#"{"new_password":"fixture-only","#, 1);
        bad(
            case,
            UpdateMailbox::request(BOX)?.with(UpdateMailbox::NEW_PASSWORD, value)?,
            &echo,
            ContractError::Value,
        );
        let nested =
            mailbox(NEW, "admin", "creating").replacen('{', r#"{"password":"fixture-only","#, 1);
        bad(
            job,
            BatchCreateMailboxes::request(&params, DOMAIN, "monthly")?,
            &format!(r#"{{"mailboxes":[{nested}]}}"#),
            ContractError::Value,
        );
        assert!(client.transport.is_complete());
    }
    assert!(buffer.iter().all(|v| *v == 0));
    Ok(())
}

#[test]
fn rotation_does_not_authorize_renewal_or_cancellation() -> Result<()> {
    let source = get_box("ready")?;
    let change = rotate(&source);
    let pass = || UpdateMailbox::request(BOX)?.with(UpdateMailbox::NEW_PASSWORD, "fixture");
    let request = pass()?;
    rejected(
        &UpdateMailbox::request(BOX)?,
        change,
        ContractError::Missing,
    );
    rejected(
        &UpdateMailbox::request(BOX)?.with_null(UpdateMailbox::NEW_PASSWORD)?,
        change,
        ContractError::Value,
    );
    for value in ["", "  ", "x\nb", "p\u{7f}"] {
        rejected(
            &UpdateMailbox::request(BOX)?.with(UpdateMailbox::NEW_PASSWORD, value)?,
            change,
            ContractError::Value,
        );
    }
    let long = "x".repeat(1025);
    rejected(
        &UpdateMailbox::request(BOX)?.with(UpdateMailbox::NEW_PASSWORD, &long)?,
        change,
        ContractError::Limit,
    );
    rejected(
        &pass()?.with(UpdateMailbox::SUBSCRIPTION_PERIOD, "canceled")?,
        change,
        ContractError::Intent,
    );
    rejected(
        &request,
        Change::UpdateMailbox {
            mailbox: &source,
            renewal: None,
            replace_password: false,
        },
        ContractError::Intent,
    );
    let approval = review(&request, change);
    let active = mailbox(BOX, "ops", "ready");
    for (response, expected) in [
        (active.replace("monthly", "yearly"), ContractError::Scope),
        (
            active.replace(
                r#""next_subscription_period":"monthly""#,
                r#""next_subscription_period":"canceled""#,
            ),
            ContractError::Scope,
        ),
        (active.replace(BOX, OTHER), ContractError::Scope),
        (active.replace(DOMAIN, OTHER), ContractError::Scope),
        (active.replace("ops@", "other@"), ContractError::Scope),
        (
            active.replace("ready", "payment_failed"),
            ContractError::Value,
        ),
        (
            active.replace("ready", "unknown_status"),
            ContractError::Value,
        ),
    ] {
        bad(approved(&approval), pass()?, &response, expected);
    }
    Ok(())
}

#[test]
fn canceling_a_rotation_scrubs_buffers_and_consumes_the_cost_permit() -> Result<()> {
    use crate::control::execute::{Delivery, Resolution};
    use cloud_sdk::transport::DeliveryPhase;
    let source = get_box("ready")?;
    let request = UpdateMailbox::request(BOX)?.with(UpdateMailbox::NEW_PASSWORD, "fixture-only")?;
    let evidence = review(&request, rotate(&source));
    let case = approved(&evidence);
    let risk = UpdateMailbox::RISK;
    assert_eq!(risk, Risk::BillableDestructive);
    for local in [true, false] {
        let client = case.client::<UpdateMailbox>(&[]);
        let prepared = client.prepare(&request, case.intent)?;
        let mut storage = PlanStorage::new();
        for lesser in [Risk::Read, Risk::Destructive, Risk::BillableMutation] {
            assert!(prepared.review(decision(lesser), &mut storage).is_err());
        }
        for state in [
            RemoteState::NoChange,
            RemoteState::Unchecked,
            RemoteState::Unsatisfied,
        ] {
            let mut confirm = decision(risk);
            if let Decision::Confirm { remote, .. } = &mut confirm {
                *remote = state;
            }
            assert!(prepared.review(confirm, &mut storage).is_err());
        }
        let mut plan = ok(prepared.review(decision(risk), &mut storage));
        {
            let mut attempt = ok(plan.authorize(CLOCK()));
            let mut body = [1; 128];
            let mut scratch = [1; 1024];
            if local {
                drop(attempt.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut scratch));
            } else {
                drop(attempt.execute_async(&client, &CLOCK, WALL, &mut body, &mut scratch));
            }
            assert_eq!(
                attempt.delivery(),
                Delivery::Failed(DeliveryPhase::PossiblySent)
            );
            assert!(body.iter().chain(&scratch).all(|b| *b == 0));
            ok(attempt.reconcile(Resolution::Applied));
            assert!(
                attempt
                    .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut scratch)
                    .is_err()
            );
        }
        assert!(plan.authorize(CLOCK()).is_err());
        assert!(client.transport.is_complete());
    }
    Ok(())
}
