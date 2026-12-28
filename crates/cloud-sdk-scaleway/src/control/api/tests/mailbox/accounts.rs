use super::*;
use BatchCreateMailboxesRequestMailboxParameters as Params;

pub(super) fn parameters<'a>(name: &'a str, value: &'a str) -> Result<Record<'a, Params>> {
    Params::object()?
        .with(Params::PASSWORD, value)?
        .with(Params::LOCAL_PART, name)
}

pub(super) fn inventory() -> Result<ControlResponse<ListMailboxes>> {
    Ok(private().exchange(
        ListMailboxes::request()?.with(ListMailboxes::PROJECT_ID, PROJECT)?,
        Method::Get,
        &format!("{ROOT}/mailboxes?project_id={PROJECT}"),
        None,
        &page("mailboxes", &mailbox(BOX, "ops", "ready")),
    ))
}

pub(super) fn provision<'a>(
    domain: &'a ControlResponse<GetDomain>,
    inventory: &'a ControlResponse<ListMailboxes>,
) -> Change<'a> {
    Change::Provision {
        domain,
        inventory,
        reserved: &["sales"],
        term: MailboxTerm::Monthly,
    }
}

#[test]
fn provision_checked_batch_matches_each_item_independent_of_order() -> Result<()> {
    let source = get_domain("ready", 1)?;
    let listing = inventory()?;
    one(&listing);
    let first = parameters("team", "fixture-a")?;
    let second = parameters("admin", "fixture-b")?;
    let params = [&first, &second];
    let expected = format!(
        concat!(
            r#"{{"mailboxes":[{{"local_part":"team","password":"fixture-a"}},"#,
            r#"{{"local_part":"admin","password":"fixture-b"}}],"domain_id":"{}","#,
            r#""subscription_period":"monthly"}}"#
        ),
        DOMAIN
    );
    let response = format!(
        r#"{{"mailboxes":[{},{}]}}"#,
        mailbox(OTHER, "admin", "waiting_payment"),
        mailbox(NEW, "team", "creating")
    );
    let batch = reviewed!(
        BatchCreateMailboxes::request(&params, DOMAIN, "monthly")?,
        provision(&source, &listing),
        Post,
        &format!("{ROOT}/batch-create-mailboxes"),
        Some(&expected),
        &response
    );
    let created = batch
        .data()?
        .get(BatchCreateMailboxesResponse::MAILBOXES)?
        .required()?;
    assert_eq!(created.len(), 2);
    let target = format!(
        "{ROOT}/mailboxes?order_by=email_asc&page=1&page_size=1000&domain_id={DOMAIN}\
         &statuses=ready&statuses=renewing&search=ops%2Bteam%20%26&project_id={PROJECT}"
    );
    let result = private().exchange(
        ListMailboxes::request()?
            .with(ListMailboxes::ORDER_BY, "email_asc")?
            .with(ListMailboxes::PAGE, 1)?
            .with(ListMailboxes::PAGE_SIZE, 1000)?
            .with(ListMailboxes::DOMAIN_ID, DOMAIN)?
            .with(ListMailboxes::STATUSES, &["ready", "renewing"])?
            .with(ListMailboxes::SEARCH, "ops+team &")?
            .with(ListMailboxes::PROJECT_ID, PROJECT)?,
        Method::Get,
        &target,
        None,
        &page("mailboxes", &mailbox(BOX, "ops", "ready")),
    );
    one(&result);
    Ok(())
}

#[test]
fn renew_cancel_rotate_delete_and_restore_have_distinct_wire_and_reviews() -> Result<()> {
    let source = routing::Snapshot::new()?;
    let mailbox_ref = &source.mailbox;
    let active = mailbox(BOX, "ops", "ready");
    let path = format!("{ROOT}/mailboxes/{BOX}");
    let update = |renewal, replace_password| Change::UpdateMailbox {
        mailbox: mailbox_ref,
        renewal,
        replace_password,
    };
    let _ = reviewed!(
        UpdateMailbox::request(BOX)?
            .with(UpdateMailbox::NEW_PASSWORD, "fixture")?
            .with(UpdateMailbox::SUBSCRIPTION_PERIOD, "yearly")?,
        update(Some(MailboxTerm::Yearly), true),
        Patch,
        &path,
        Some(r#"{"subscription_period":"yearly","new_password":"fixture"}"#),
        &active.replace(
            r#""next_subscription_period":"monthly""#,
            r#""next_subscription_period":"yearly""#
        )
    );
    let _ = reviewed!(
        UpdateMailbox::request(BOX)?.with(UpdateMailbox::SUBSCRIPTION_PERIOD, "canceled")?,
        update(Some(MailboxTerm::Canceled), false),
        Patch,
        &path,
        Some(r#"{"subscription_period":"canceled"}"#),
        &active.replace(
            r#""next_subscription_period":"monthly""#,
            r#""next_subscription_period":"canceled""#
        )
    );
    let _ = reviewed!(
        UpdateMailbox::request(BOX)?.with(UpdateMailbox::NEW_PASSWORD, "synthetic\"only")?,
        update(None, true),
        Patch,
        &path,
        Some(r#"{"new_password":"synthetic\"only"}"#),
        &active
    );
    let scheduled = mailbox(BOX, "ops", "deletion_scheduled");
    let _ = reviewed!(
        DeleteMailbox::request(BOX)?,
        Change::DeleteMailbox(source.routing()),
        Delete,
        &path,
        None,
        &scheduled
    );
    let pending = get_box("deletion_scheduled")?;
    let now = Timestamp::parse("2025-03-01T00:00:00Z")?;
    let restored = reviewed!(
        RestoreMailbox::request(BOX)?,
        Change::RestoreMailbox {
            mailbox: &pending,
            now
        },
        Post,
        &format!("{path}/restore"),
        Some("{}"),
        &mailbox(BOX, "ops", "restoring")
    );
    assert!(
        restored
            .data()?
            .get(Mailbox::STATUS)?
            .required()?
            .inspect(|s| s == "restoring")?
    );
    Ok(())
}
