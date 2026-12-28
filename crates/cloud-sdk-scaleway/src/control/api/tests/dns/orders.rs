use super::*;
use reg::TransferInDomainRequestTransferRequest as Transfer;

#[test]
fn priced_purchase_and_multi_domain_renewal_match_the_returned_set() -> Result<()> {
    let names = [NAME];
    let buy = || {
        reg::BuyDomains::request(&names, 1, PROJECT, false)?
            .with(reg::BuyDomains::OWNER_CONTACT_ID, CONTACT)
    };
    let purchase = run(
        &priced(
            review(&buy()?, DnsChange::Buy),
            &[DnsOffer::new(NAME, DnsChange::Buy, 100).years(1, 10)],
        ),
        buy()?,
        Method::Post,
        "buy-domains",
        Some(&format!(
            r#"{{"domains":["{NAME}"],"duration_in_years":1,"project_id":"{PROJECT}","owner_contact_id":"{CONTACT}","auto_renew":false}}"#
        )),
        &order(),
    );
    purchase.data()?.verify_dns_task(id(TASK))?;
    assert_eq!(
        purchase.data()?.verify_dns_task(id(OTHER)),
        Err(ContractError::Scope)
    );
    let domains = [NAME, "other.test"];
    let terms = [
        DnsOffer::new(NAME, DnsChange::Renew, 60).years(1, 3),
        DnsOffer::new("other.test", DnsChange::Renew, 40).years(2, 5),
    ];
    let renew = || reg::RenewDomains::request(&domains, 2, false);
    let result = order().replace(r#"["example.test"]"#, r#"["other.test","example.test"]"#);
    let _ = run(
        &priced(review(&renew()?, DnsChange::Renew), &terms),
        renew()?,
        Method::Post,
        "renew-domains",
        Some(
            r#"{"domains":["example.test","other.test"],"duration_in_years":2,"force_late_renewal":false}"#,
        ),
        &result,
    );
    Ok(())
}

#[test]
fn automatic_renewal_changes_require_separate_cost_permits() -> Result<()> {
    let enable = || reg::EnableDomainAutoRenew::request(NAME);
    let enabled = DnsChange::AutoRenew;
    let _ = run(
        &priced(
            review(&enable()?, enabled)
                .evidence(registrar(enabled))
                .recurring(),
            &[DnsOffer::new(NAME, enabled, 100)],
        ),
        enable()?,
        Method::Post,
        &format!("domains/{NAME}/enable-auto-renew"),
        Some("{}"),
        &domain().replace("disabled", "enabling"),
    );
    let disable = || reg::DisableDomainAutoRenew::request(NAME);
    let disabled = DnsChange::StopRenewal;
    let _ = run(
        &priced(
            review(&disable()?, disabled).evidence(registrar(disabled)),
            &[DnsOffer::new(NAME, disabled, 100)],
        ),
        disable()?,
        Method::Post,
        &format!("domains/{NAME}/disable-auto-renew"),
        Some("{}"),
        &domain(),
    );
    Ok(())
}

#[test]
fn owner_trade_bound_to_the_new_contact_and_project() -> Result<()> {
    let change = || {
        reg::TradeDomain::request(NAME)?
            .with(reg::TradeDomain::PROJECT_ID, PROJECT)?
            .with(reg::TradeDomain::NEW_OWNER_CONTACT_ID, CONTACT)
    };
    let _ = run(
        &priced(
            review(&change()?, DnsChange::Trade).evidence(registrar(DnsChange::Trade)),
            &[DnsOffer::new(NAME, DnsChange::Trade, 100)],
        ),
        change()?,
        Method::Post,
        &format!("domains/{NAME}/trade"),
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","new_owner_contact_id":"{CONTACT}"}}"#
        )),
        &order(),
    );
    Ok(())
}

#[test]
fn transfer_in_list_and_a_distinct_reviewed_retry() -> Result<()> {
    let item = Transfer::object()?
        .with(Transfer::DOMAIN, NAME)?
        .with(Transfer::AUTH_CODE, HELD)?;
    let entries = [&item];
    let transfer = || {
        reg::TransferInDomain::request(&entries, PROJECT)?
            .with(reg::TransferInDomain::OWNER_CONTACT_ID, CONTACT)
    };
    let _ = run(
        &priced(
            review(&transfer()?, DnsChange::Transfer),
            &[DnsOffer::new(NAME, DnsChange::Transfer, 100)],
        ),
        transfer()?,
        Method::Post,
        "domains/transfer-domains",
        Some(&format!(
            r#"{{"domains":[{{"domain":"{NAME}","auth_code":"fictional-value"}}],"project_id":"{PROJECT}","owner_contact_id":"{CONTACT}"}}"#
        )),
        &order(),
    );
    let request = reg::ListInboundTransfers::request(1, PROJECT, ORG, NAME)?
        .with(reg::ListInboundTransfers::PAGE_SIZE, 10)?;
    let inbound = format!(
        r#"{{"id":"{TRANSFER}","project_id":"{PROJECT}","domain":"{NAME}","status":"err_invalid_authcode","task_id":"{TASK}","created_at":"{START}","last_updated_at":"{END}"}}"#
    );
    let _ = read(
        request,
        &format!(
            "inbound-transfers?page=1&page_size=10&project_id={PROJECT}&organization_id={ORG}&domain={NAME}"
        ),
        &page("inbound_transfers", &inbound),
    );
    let retry = || {
        reg::RetryInboundTransfer::request(NAME, PROJECT)?
            .with(reg::RetryInboundTransfer::AUTH_CODE, HELD)
    };
    let _ = run(
        &priced(
            review(&retry()?, DnsChange::Retry).evidence(failed("err_invalid_authcode")),
            &[DnsOffer::new(NAME, DnsChange::Retry, 100)],
        ),
        retry()?,
        Method::Post,
        "retry-inbound-transfer",
        Some(&format!(
            r#"{{"domain":"{NAME}","project_id":"{PROJECT}","auth_code":"fictional-value"}}"#
        )),
        "{}",
    );
    Ok(())
}

#[test]
fn payment_side_effects_and_late_renewal_cannot_be_implicit() -> Result<()> {
    let names = [NAME];
    let patch = reg::UpdateContactRequest::object(CONTACT)?
        .with(reg::UpdateContactRequest::EMAIL, "new@example.test")?;
    let request = reg::BuyDomains::request(&names, 1, PROJECT, true)?
        .with(reg::BuyDomains::OWNER_CONTACT_UPDATE, &patch)?;
    let quotes = [DnsOffer::new(NAME, DnsChange::Buy, 100).years(1, 10)];
    let proof = priced(review(&request, DnsChange::Buy), &quotes);
    approved(&proof.recurring()).rejects(&request, ContractError::Intent);
    approved(&proof.update_owner_on_payment()).rejects(&request, ContractError::Intent);
    let accepted = proof.recurring().update_owner_on_payment();
    let client = approved(&accepted).client::<reg::BuyDomains>(&[]);
    let _ = client.prepare(&request, approved(&accepted).intent)?;
    let late = reg::RenewDomains::request(&names, 2, true)?;
    let quote = [DnsOffer::new(NAME, DnsChange::Renew, 100).years(1, 5)];
    approved(&priced(review(&late, DnsChange::LateRenew), &quote))
        .rejects(&late, ContractError::Intent);
    let quote = [DnsOffer::new(NAME, DnsChange::LateRenew, 100).years(1, 1)];
    approved(&priced(review(&late, DnsChange::LateRenew), &quote))
        .rejects(&late, ContractError::Limit);
    Ok(())
}
