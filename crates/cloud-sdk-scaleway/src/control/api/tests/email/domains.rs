use super::*;

#[test]
fn scoped_inventory_repeats_filters_and_observes_dns_and_reputation() -> Result<()> {
    let details = domain("checked").replace(r#""autoconfig":false"#,
        r#""autoconfig":false,"records":{"dkim":{"name":"selector._domainkey","value":"v=DKIM1; p=TEST"},"mx":{"name":"@","value":"mx.example.test"}},"reputation":{"status":"good","score":93,"previous_score":null},"statistics":{"total_count":8,"sent_count":5,"failed_count":1,"canceled_count":0}"#);
    let list = ListDomains::request()?
        .with(ListDomains::NAME, HOST)?
        .with(ListDomains::PROJECT_ID, PROJECT)?
        .with(ListDomains::STATUS, &["checked", "invalid"])?
        .with(ListDomains::PAGE, 1)?
        .with(ListDomains::PAGE_SIZE, 1000)?;
    let result = cx().exchange(list, Method::Get,
        &format!("{BASE}/domains?page=1&page_size=1000&project_id={PROJECT}&status=checked&status=invalid&name={HOST}"),
        None, &format!(r#"{{"domains":[{details}],"total_count":1}}"#));
    assert_eq!(result.page().and_then(Page::total), Some(1));
    let items = result
        .data()?
        .get(ListDomainsResponse::DOMAINS)?
        .required()?;
    let item = items.iter().next().ok_or(ContractError::Missing)??;
    assert_eq!(
        item.get(Domain::REPUTATION)?
            .required()?
            .get(DomainReputation::SCORE)?
            .required()?,
        93
    );
    let _ = Case {
        account: org(),
        ..cx()
    }
    .exchange(
        ListDomains::request()?.with(ListDomains::ORGANIZATION_ID, ORG)?,
        Method::Get,
        &format!("{BASE}/domains?organization_id={ORG}"),
        None,
        &format!(r#"{{"domains":[{details}],"total_count":1}}"#),
    );
    Ok(())
}

#[test]
fn register_check_observe_configure_and_revoke_are_separate_operations() -> Result<()> {
    let create = EmailReview::Register {
        project: project_id(),
        name: HOST,
        autoconfig: false,
        accept_tos: None,
    };
    let _ = approved(&create).exchange(
        CreateDomain::request(PROJECT, HOST)?,
        Method::Post,
        &format!("{BASE}/domains"),
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","domain_name":"{HOST}"}}"#
        )),
        &domain("unchecked"),
    );
    let current = read_domain("unchecked")?;
    let url = format!("{BASE}/domains/{DOMAIN}");
    let result = approved(&EmailReview::Verify(&current)).exchange(
        CheckDomain::request(DOMAIN)?,
        Method::Post,
        &format!("{url}/check"),
        Some("{}"),
        &domain("pending"),
    );
    assert!(
        result
            .data()?
            .get(Domain::STATUS)?
            .required()?
            .inspect(|s| s == "pending")?
    );
    let verified = read_domain("checked")?;
    let status = format!(
        r#"{{"domain_id":"{DOMAIN}","domain_name":"{HOST}","dkim_record":{{"status":"valid"}},"spf_record":{{"status":"valid"}},"dmarc_record":{{"status":"valid"}},"mx_record":{{"status":"not_found","error":"missing"}},"autoconfig_state":{{"enabled":false,"autoconfigurable":true}}}}"#
    );
    let _ = approved(&EmailReview::Domain(&verified)).exchange(
        GetDomainLastStatus::request(DOMAIN)?,
        Method::Get,
        &format!("{url}/verification"),
        None,
        &status,
    );
    let _ = approved(&EmailReview::Configure {
        domain: &verified,
        enabled: true,
    })
    .exchange(
        UpdateDomain::request(DOMAIN, true)?,
        Method::Patch,
        &url,
        Some(r#"{"autoconfig":true}"#),
        &domain("autoconfiguring").replace("false", "true"),
    );
    let _ = approved(&EmailReview::Revoke(&verified)).exchange(
        RevokeDomain::request(DOMAIN)?,
        Method::Post,
        &format!("{url}/revoke"),
        Some("{}"),
        &domain("revoked"),
    );
    Ok(())
}

#[test]
fn location_filters_scope_and_replacement_are_independent() -> Result<()> {
    for route in [Locality::Global, Locality::Regional(Region::NlAms)] {
        assert!(ListDomains::route(route).is_err());
    }
    let case = cx();
    let get = GetDomain::request(DOMAIN)?;
    Case {
        intent: Intent::default(),
        ..case
    }
    .rejects(&get, ContractError::Intent);
    case.rejects(&ListDomains::request()?, ContractError::Scope);
    case.rejects(
        &ListDomains::request()?.with(ListDomains::ORGANIZATION_ID, ORG)?,
        ContractError::Scope,
    );
    case.rejects(
        &ListDomains::request()?.with(ListDomains::PROJECT_ID, ORG)?,
        ContractError::Scope,
    );
    case.rejects(
        &ListDomains::request()?.with(ListDomains::PAGE_SIZE, 1001)?,
        ContractError::Limit,
    );
    case.rejects(
        &ListDomains::request()?.with(ListDomains::PAGE, 0)?,
        ContractError::Value,
    );
    case.rejects(
        &ListDomains::request()?.with(ListDomains::STATUS, &["invalid", "invalid"])?,
        ContractError::Duplicate,
    );
    let current = read_domain("checked")?;
    let evidence = EmailReview::Revoke(&current);
    let request = RevokeDomain::request(DOMAIN)?;
    case.rejects(&request, ContractError::Intent);
    approved(&evidence).rejects(&RevokeDomain::request(OTHER)?, ContractError::Scope);
    approved(&evidence).rejects(&CheckDomain::request(DOMAIN)?, ContractError::Intent);
    Case {
        intent: case.intent.email(&evidence).accept_contract(),
        ..case
    }
    .rejects(&request, ContractError::Intent);
    Case {
        intent: case.intent.accept_contract().email(&evidence),
        ..Case::default()
    }
    .rejects(
        &crate::control::account::v3::contract::ValidateContractSignature::request(DOMAIN)?,
        ContractError::Intent,
    );
    let revoked = read_domain("revoked")?;
    approved(&EmailReview::Revoke(&revoked)).rejects(&request, ContractError::Intent);
    approved(&EmailReview::Configure {
        domain: &current,
        enabled: false,
    })
    .rejects(&UpdateDomain::request(DOMAIN, true)?, ContractError::Intent);
    Ok(())
}

#[test]
fn ownership_legacy_terms_and_dns_automation_are_checked_separately() -> Result<()> {
    let review = EmailReview::Register {
        project: project_id(),
        name: HOST,
        autoconfig: false,
        accept_tos: None,
    };
    for bad in [
        "localhost",
        "a..b",
        "-mail.example.test",
        "a b.test",
        "*.example.test",
        "127.0.0.1",
    ] {
        approved(&review).rejects(&CreateDomain::request(PROJECT, bad)?, ContractError::Value);
    }
    approved(&review).rejects(
        &CreateDomain::request(PROJECT, "example.test")?,
        ContractError::Scope,
    );
    for f in [CreateDomain::ACCEPT_TOS, CreateDomain::AUTOCONFIG] {
        approved(&review).rejects(
            &CreateDomain::request(PROJECT, HOST)?.with(f, true)?,
            ContractError::Intent,
        );
    }
    let _ = approved(&EmailReview::Register { project:project_id(),name:HOST,autoconfig:true,accept_tos:Some(true) })
        .exchange(CreateDomain::request(PROJECT, HOST)?
            .with(CreateDomain::AUTOCONFIG,true)?.with(CreateDomain::ACCEPT_TOS,true)?,
            Method::Post,&format!("{BASE}/domains"),
            Some(&format!(r#"{{"project_id":"{PROJECT}","domain_name":"{HOST}","accept_tos":true,"autoconfig":true}}"#)),
            &domain("autoconfiguring").replace("false","true"));
    Ok(())
}

#[test]
fn wrong_identity_or_invalid_status_records_never_become_evidence() -> Result<()> {
    let raw = domain("checked");
    for bad in [
        raw.replace(PROJECT, OTHER),
        raw.replace(ORG, OTHER),
        raw.replace(DOMAIN, OTHER),
        raw.replace("fr-par", "nl-ams"),
        raw.replace(HOST, "a..example.test"),
        raw.replace(
            r#""autoconfig":false"#,
            r#""reputation":{"status":"good","score":101}"#,
        ),
        raw.replace(r#""autoconfig":false"#, r#""records":{"spf":{}}"#),
        raw.replace(
            r#""status":"checked""#,
            r#""status":"checked","status":"pending""#,
        ),
    ] {
        rejected(
            cx(),
            &GetDomain::request(DOMAIN)?,
            Method::Get,
            &format!("{BASE}/domains/{DOMAIN}"),
            None,
            &bad,
        )?;
    }
    let current = read_domain("checked")?;
    let request = GetDomainLastStatus::request(DOMAIN)?;
    cx().rejects(&request, ContractError::Intent);
    rejected(
        approved(&EmailReview::Domain(&current)),
        &request,
        Method::Get,
        &format!("{BASE}/domains/{DOMAIN}/verification"),
        None,
        &format!(r#"{{"domain_id":"{DOMAIN}","domain_name":"other.example.test"}}"#),
    )?;
    let _ = read_domain("future_state")?;
    Ok(())
}
