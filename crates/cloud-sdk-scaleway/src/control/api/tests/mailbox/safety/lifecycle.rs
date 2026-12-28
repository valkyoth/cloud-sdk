use super::*;
use accounts::{inventory, parameters, provision};

#[test]
fn restoration_requires_the_correct_account_and_a_live_recovery_window() -> Result<()> {
    let pending = get_box("deletion_scheduled")?;
    let request = RestoreMailbox::request(BOX)?;
    for timestamp in [
        "2025-01-01T00:00:00Z",
        "2025-05-01T12:00:00Z",
        "2026-01-01T00:00:00Z",
    ] {
        let now = Timestamp::parse(timestamp)?;
        rejected(
            &request,
            Change::RestoreMailbox {
                mailbox: &pending,
                now,
            },
            ContractError::Intent,
        );
    }
    let now = Timestamp::parse("2025-03-01T00:00:00Z")?;
    let source = routing::Snapshot::new()?;
    for status in ["ready", "locked", "deleting", "payment_failed", "restoring"] {
        let wrong = get_box(status)?;
        rejected(
            &request,
            Change::RestoreMailbox {
                mailbox: &wrong,
                now,
            },
            ContractError::Intent,
        );
        if status != "ready" {
            rejected(
                &DeleteMailbox::request(BOX)?,
                Change::DeleteMailbox(MailboxRouting {
                    mailbox: &wrong,
                    ..source.routing()
                }),
                ContractError::Intent,
            );
        }
    }
    let change = Change::RestoreMailbox {
        mailbox: &pending,
        now,
    };
    rejected(
        &RestoreMailbox::request(OTHER)?,
        change,
        ContractError::Scope,
    );
    let evidence = review(&request, change);
    for (response, expected) in [
        (mailbox(OTHER, "ops", "restoring"), ContractError::Scope),
        (mailbox(BOX, "other", "restoring"), ContractError::Scope),
        (
            mailbox(BOX, "ops", "deletion_scheduled"),
            ContractError::Value,
        ),
        (
            mailbox(BOX, "ops", "deletion_scheduled")
                .replace(r#""status":"deletion_scheduled""#, r#""status":"ready""#),
            ContractError::Value,
        ),
    ] {
        bad(
            approved(&evidence),
            RestoreMailbox::request(BOX)?,
            &response,
            expected,
        );
    }
    Ok(())
}

#[test]
fn batch_rejects_conflicts_incomplete_inventory_unverified_zone_and_implicit_terms() -> Result<()> {
    use BatchCreateMailboxesRequestMailboxParameters as P;
    let domain = get_domain("ready", 1)?;
    let listing = inventory()?;
    let change = provision(&domain, &listing);
    let good = parameters("team", "fixture")?;
    let items = [&good];
    let request = BatchCreateMailboxes::request(&items, DOMAIN, "monthly")?;
    for (entry, expected) in [
        (
            P::object()?.with(P::LOCAL_PART, "team")?,
            ContractError::Missing,
        ),
        (
            P::object()?.with(P::PASSWORD, "fixture")?,
            ContractError::Missing,
        ),
        (parameters("opS", "fixture")?, ContractError::Duplicate),
        (parameters("Sales", "fixture")?, ContractError::Duplicate),
        (parameters("x..y", "fixture")?, ContractError::Value),
        (parameters("admin", " ")?, ContractError::Value),
    ] {
        rejected(
            &BatchCreateMailboxes::request(&[&entry], DOMAIN, "monthly")?,
            change,
            expected,
        );
    }
    let other = parameters("Team", "second")?;
    rejected(
        &BatchCreateMailboxes::request(&[&good, &other], DOMAIN, "monthly")?,
        change,
        ContractError::Duplicate,
    );
    rejected(
        &BatchCreateMailboxes::request(&[&good; 20], DOMAIN, "monthly")?,
        change,
        ContractError::Limit,
    );
    rejected(
        &BatchCreateMailboxes::request(&[], DOMAIN, "monthly")?,
        change,
        ContractError::Missing,
    );
    rejected(
        &BatchCreateMailboxes::request(&items, OTHER, "monthly")?,
        change,
        ContractError::Scope,
    );
    for term in ["canceled", "unknown_subscription_period", "yearly"] {
        rejected(
            &BatchCreateMailboxes::request(&items, DOMAIN, term)?,
            change,
            ContractError::Intent,
        );
    }
    for source in [get_domain("validation_failed", 1)?, get_domain("ready", 0)?] {
        rejected(
            &request,
            provision(&source, &listing),
            ContractError::Intent,
        );
    }
    let incomplete = private().exchange(
        ListMailboxes::request()?
            .with(ListMailboxes::PROJECT_ID, PROJECT)?
            .with(ListMailboxes::PAGE_SIZE, 1)?,
        Method::Get,
        &format!("{ROOT}/mailboxes?page_size=1&project_id={PROJECT}"),
        None,
        &format!(
            r#"{{"mailboxes":[{}],"total_count":2}}"#,
            mailbox(BOX, "ops", "ready")
        ),
    );
    rejected(
        &request,
        provision(&domain, &incomplete),
        ContractError::Intent,
    );
    let evidence = review(&request, change);
    let valid = mailbox(NEW, "team", "creating");
    for (received, error) in [
        (String::new(), ContractError::Scope),
        (
            valid.replace("example.test", "other.test"),
            ContractError::Scope,
        ),
        (valid.replace(NEW, BOX), ContractError::Duplicate),
        (valid.replace("monthly", "yearly"), ContractError::Scope),
        (valid.replace("creating", "deleting"), ContractError::Value),
        (valid.replace("team@", "ops@"), ContractError::Scope),
        (valid.replace(DOMAIN, OTHER), ContractError::Scope),
    ] {
        bad(
            approved(&evidence),
            BatchCreateMailboxes::request(&items, DOMAIN, "monthly")?,
            &format!(r#"{{"mailboxes":[{received}]}}"#),
            error,
        );
    }
    Ok(())
}
