use super::*;

pub(super) fn records() -> String {
    format!(
        r#"{{"domain_validation":{{"id":"{DNS}","domain_id":"{DOMAIN}","status":"not_found",
        "level":"required","dns_type":"txt_dns_type","dns_name":"_proof.example.test.",
        "dns_value":"synthetic-only","error":null,"created_at":null,"updated_at":null}},
        "mx":{{"id":"{OTHER}","domain_id":"{DOMAIN}","status":"valid","level":"recommended",
        "dns_type":"mx_dns_type","dns_name":"@","dns_value":"10 mx.example.test."}}}}"#
    )
}

#[test]
fn domain_registration_validation_and_empty_deletion() -> Result<()> {
    let path = format!("{ROOT}/domains");
    let target = format!(
        "{path}?order_by=mailbox_total_count_desc&page=1&page_size=100&project_id={PROJECT}\
         &statuses=waiting_validation&statuses=ready&search=example.test"
    );
    let list = public().exchange(
        ListDomains::request()?
            .with(ListDomains::ORDER_BY, "mailbox_total_count_desc")?
            .with(ListDomains::PAGE, 1)?
            .with(ListDomains::PAGE_SIZE, 100)?
            .with(ListDomains::PROJECT_ID, PROJECT)?
            .with(ListDomains::STATUSES, &["waiting_validation", "ready"])?
            .with(ListDomains::SEARCH, "example.test")?,
        Method::Get,
        &target,
        None,
        &page("domains", &domain("ready", 0)),
    );
    one(&list);
    let result = reviewed!(
        CreateDomain::request(PROJECT, "example.test")?,
        Change::RegisterDomain("example.test"),
        Post,
        &path,
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","name":"example.test"}}"#
        )),
        &domain("creating", 0),
    );
    assert!(
        result
            .data()?
            .get(Domain::STATUS)?
            .required()?
            .inspect(|s| s == "creating")?
    );
    let observed = get_domain("waiting_validation", 0)?;
    let records = reviewed!(
        GetDomainRecords::request(DOMAIN)?,
        Change::DomainRecords(&observed),
        Get,
        &format!("{path}/{DOMAIN}/records"),
        None,
        &records(),
    );
    let token = records
        .data()?
        .get(GetDomainRecordsResponse::DOMAIN_VALIDATION)?
        .required()?
        .get(DomainRecord::DNS_VALUE)?
        .required()?;
    assert_eq!(format!("{token:?}"), "Observed([redacted])");
    let response = reviewed!(
        ValidateDomainRecords::request(DOMAIN)?,
        Change::ValidateDomain {
            domain: &observed,
            records: &records
        },
        Post,
        &format!("{path}/{DOMAIN}/validate-records"),
        Some("{}"),
        "",
    );
    assert!(response.data().is_err());
    let _ = reviewed!(
        DeleteDomain::request(DOMAIN)?,
        Change::DeleteDomain(&observed),
        Delete,
        &format!("{path}/{DOMAIN}"),
        None,
        &domain("deleting", 0),
    );
    Ok(())
}

#[test]
fn scope_and_dns_authority_are_not_inferred_from_opaque_ids() -> Result<()> {
    let r = ListDomains::request()?;
    public().rejects(&r, ContractError::Scope);
    let all = Case::default().exchange(
        r,
        Method::Get,
        &format!("{ROOT}/domains"),
        None,
        &page("domains", &domain("waiting_validation", 0)),
    );
    one(&all);
    let active = get_domain("ready", 1)?;
    let delete = DeleteDomain::request(DOMAIN)?;
    let review_active = review(&delete, Change::DeleteDomain(&active));
    approved(&review_active).rejects(&delete, ContractError::Intent);
    let wrong = GetDomainRecords::request(OTHER)?;
    let evidence = review(&wrong, Change::DomainRecords(&active));
    approved(&evidence).rejects(&wrong, ContractError::Scope);
    let read = GetDomainRecords::request(DOMAIN)?;
    let evidence = review(&read, Change::DomainRecords(&active));
    let case = approved(&evidence);
    Case {
        intent: Intent::default().mailbox(&evidence),
        ..public()
    }
    .rejects(&read, ContractError::Intent);
    for (doc, error) in [
        (records().replace(DOMAIN, OTHER), ContractError::Scope),
        (
            records().replace("example.test.", "notexample.test."),
            ContractError::Scope,
        ),
        (
            records().replace("synthetic-only", ""),
            ContractError::Value,
        ),
        (
            records().replace("txt_dns_type", "unknown_dns_type"),
            ContractError::Value,
        ),
        (
            records().replace("not_found", "unknown_status"),
            ContractError::Value,
        ),
        (records().replace(OTHER, DNS), ContractError::Duplicate),
        ("{}".into(), ContractError::Missing),
    ] {
        bad(case, GetDomainRecords::request(DOMAIN)?, &doc, error);
    }
    for name in [
        "localhost",
        ".a.test",
        "test.",
        "a..test",
        "-a.test",
        "127.0.0.1",
        "https://example.test",
        "*.test",
    ] {
        let r = CreateDomain::request(PROJECT, name)?;
        let evidence = review(&r, Change::RegisterDomain(name));
        approved(&evidence).rejects(&r, ContractError::Value);
    }
    let create = CreateDomain::request(PROJECT, "example.test")?;
    let evidence = review(&create, Change::RegisterDomain("wrong.test"));
    approved(&evidence).rejects(&create, ContractError::Intent);
    Ok(())
}
