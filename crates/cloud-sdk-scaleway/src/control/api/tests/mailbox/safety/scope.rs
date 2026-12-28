use super::*;

#[test]
fn filters_scope_and_page_boundaries_fail_closed() -> Result<()> {
    let list = || ListMailboxes::request()?.with(ListMailboxes::PROJECT_ID, PROJECT);
    private().rejects(&ListMailboxes::request()?, ContractError::Scope);
    private().rejects(
        &ListMailboxes::request()?.with(ListMailboxes::PROJECT_ID, OTHER)?,
        ContractError::Scope,
    );
    private().rejects(
        &list()?.with(ListMailboxes::STATUSES, &["ready", "ready"])?,
        ContractError::Duplicate,
    );
    private().rejects(
        &list()?.with(ListMailboxes::STATUSES, &["unknown_status"])?,
        ContractError::Value,
    );
    private().rejects(
        &list()?.with(ListMailboxes::SEARCH, "  ")?,
        ContractError::Value,
    );
    private().rejects(
        &list()?.with(ListMailboxes::PAGE_SIZE, 1001)?,
        ContractError::Limit,
    );
    private().rejects(&ListForwardings::request()?, ContractError::Combination);
    private().rejects(
        &ListForwardings::request()?
            .with(ListForwardings::ORGANIZATION_ID, ORG)?
            .with(ListForwardings::PROJECT_ID, PROJECT)?,
        ContractError::Combination,
    );
    let account = mailbox(BOX, "ops", "ready");
    let row = page("mailboxes", &account);
    bad(
        private(),
        list()?,
        r#"{"mailboxes":[],"total_count":1}"#,
        ContractError::Value,
    );
    for (response, expected) in [
        (row.replace(ORG, OTHER), ContractError::Scope),
        (row.replace(PROJECT, OTHER), ContractError::Scope),
        (row.replace("ops@", "a@@"), ContractError::Value),
        (
            row.replace("2025-01-02", "2024-01-02"),
            ContractError::Value,
        ),
        (
            row.replace("2025-02-01", "2025-01-01"),
            ContractError::Value,
        ),
        (
            row.replace("ready", "deletion_scheduled"),
            ContractError::Missing,
        ),
        (
            row.replace("monthly", "unknown_subscription_period"),
            ContractError::Value,
        ),
        (
            row.replace(r#""total_count":"1""#, r#""total_count":"0""#),
            ContractError::Value,
        ),
        (
            format!(r#"{{"mailboxes":[{account},{account}],"total_count":2}}"#),
            ContractError::Duplicate,
        ),
    ] {
        bad(private(), list()?, &response, expected);
    }
    bad(
        private(),
        list()?.with(ListMailboxes::STATUSES, &["renewing"])?,
        &row,
        ContractError::Scope,
    );
    bad(
        private(),
        list()?.with(ListMailboxes::DOMAIN_ID, OTHER)?,
        &row,
        ContractError::Scope,
    );
    bad(
        private(),
        list()?
            .with(ListMailboxes::PAGE, 2)?
            .with(ListMailboxes::PAGE_SIZE, 10)?,
        &row,
        ContractError::Value,
    );
    Ok(())
}

#[test]
fn domain_metadata_is_not_a_transport_or_ownership_grant() -> Result<()> {
    let d = domain("ready", 0);
    for url in [
        "https://user@example.test",
        "http://webmail.example.test",
        "https://127.0.0.1",
        "https://example.test:0",
        "javascript:mail",
    ] {
        bad(
            public(),
            GetDomain::request(DOMAIN)?,
            &d.replace("https://webmail.example.test/", url),
            ContractError::Value,
        );
    }
    let pending = get_domain("waiting_validation", 0)?;
    let records = reviewed!(
        GetDomainRecords::request(DOMAIN)?,
        Change::DomainRecords(&pending),
        Get,
        &format!("{ROOT}/domains/{DOMAIN}/records"),
        None,
        &domains::records().replace("not_found", "validating")
    );
    let validate = ValidateDomainRecords::request(DOMAIN)?;
    rejected(
        &validate,
        Change::ValidateDomain {
            domain: &pending,
            records: &records,
        },
        ContractError::Intent,
    );
    let bound = get_domain("ready", 0)?;
    rejected(
        &validate,
        Change::ValidateDomain {
            domain: &bound,
            records: &records,
        },
        ContractError::Intent,
    );
    let delete = DeleteDomain::request(DOMAIN)?;
    let evidence = review(&delete, Change::DeleteDomain(&bound));
    bad(
        approved(&evidence),
        DeleteDomain::request(DOMAIN)?,
        &domain("deleting", 1),
        ContractError::Value,
    );
    bad(
        approved(&evidence),
        DeleteDomain::request(DOMAIN)?,
        &domain("deleting", 0).replace("example.test", "other.test"),
        ContractError::Scope,
    );
    Ok(())
}
