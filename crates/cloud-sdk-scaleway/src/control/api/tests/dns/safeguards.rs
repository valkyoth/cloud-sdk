use super::*;
use cloud_sdk_sanitization::SecretBuffer;

#[test]
fn no_ambiguous_names_or_unscoped_reads() -> Result<()> {
    for name in [
        "EXAMPLE.test",
        "a..test",
        "example.test.",
        "-a.test",
        "*.test",
        "xn--.test",
        "192.0.2.1",
        "example.test:443",
    ] {
        let request = reg::GetDomain::request(name)?;
        cx().rejects(&request, ContractError::Value);
    }
    let long = format!("{}.test", "a".repeat(64));
    cx().rejects(&reg::GetDomain::request(&long)?, ContractError::Value);
    let request = reg::GetDomain::request(NAME)?;
    Case {
        intent: Intent::default(),
        ..cx()
    }
    .rejects(&request, ContractError::Intent);
    Case {
        account: AccountScope::Unscoped,
        ..cx()
    }
    .rejects(&request, ContractError::Scope);
    cx().rejects(&reg::ListTasks::request()?, ContractError::Scope);
    cx().rejects(
        &reg::ListTasks::request()?.with(reg::ListTasks::PROJECT_ID, OTHER)?,
        ContractError::Scope,
    );
    cx().rejects(
        &reg::ListTasks::request()?.with(reg::ListTasks::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    cx().rejects(
        &reg::ListTasks::request()?.with(reg::ListTasks::PAGE, 0)?,
        ContractError::Value,
    );
    Ok(())
}

#[test]
fn zone_approval_cannot_leak_to_another_action_account_or_target() -> Result<()> {
    let request = z::DeleteDNSZone::request(NAME, PROJECT)?;
    let proof = review(&request, DnsChange::DeleteZone).evidence(zone_state());
    approved(&proof).rejects(
        &z::DeleteDNSZone::request(SUB, PROJECT)?,
        ContractError::Intent,
    );
    approved(&proof).rejects(
        &z::DeleteDNSZone::request(NAME, OTHER)?,
        ContractError::Scope,
    );
    approved(&proof).rejects(
        &z::ClearDNSZoneRecords::request(NAME)?,
        ContractError::Intent,
    );
    approved(&DnsReview::new(org(), DnsChange::DeleteZone, &request).evidence(zone_state()))
        .rejects(&request, ContractError::Intent);
    Case {
        intent: approved(&proof).intent.accept_contract(),
        ..cx()
    }
    .rejects(&request, ContractError::Intent);
    approved(&proof.evidence(DnsEvidence::Zone {
        zone: SUB,
        scaleway_ns: true,
    }))
    .rejects(&request, ContractError::Scope);
    let clone = z::CloneDNSZone::request(NAME, SUB, true, PROJECT)?;
    approved(&review(&clone, DnsChange::Clone).evidence(zone_state()))
        .rejects(&clone, ContractError::Intent);
    let history = z::RestoreDNSZoneVersion::request(OTHER)?;
    approved(&review(&history, DnsChange::Restore).evidence(archive()))
        .rejects(&history, ContractError::Scope);
    Ok(())
}

#[test]
fn imports_reject_unknown_directives_and_enforce_file_bounds() -> Result<()> {
    use z::{
        ImportRawDNSZone as Raw, ImportRawDNSZoneRequestAXFRSource as Transfer,
        ImportRawDNSZoneRequestBindSource as Bind,
    };
    let huge = "a".repeat(128 * 1024 + 1);
    let crowded = "x\n".repeat(4097);
    for (data, error) in [
        ("$INCLUDE file", ContractError::Value),
        ("$TTL invalid\n@ IN A 192.0.2.1", ContractError::Value),
        (
            "$ORIGIN example.test. extra\n@ IN A 192.0.2.1",
            ContractError::Value,
        ),
        (
            "$ORIGIN example.test\n@ IN A 192.0.2.1",
            ContractError::Scope,
        ),
        ("$gEnErAtE 1-3", ContractError::Value),
        ("; only a comment", ContractError::Missing),
        (
            "$ORIGIN other.test.\n@ IN A 192.0.2.1",
            ContractError::Scope,
        ),
        (huge.as_str(), ContractError::Limit),
        (crowded.as_str(), ContractError::Limit),
    ] {
        let source = Bind::object()?.with(Bind::CONTENT, data)?;
        let request = Raw::request(NAME, PROJECT)?.with(Raw::BIND_SOURCE, &source)?;
        approved(&review(&request, DnsChange::Import).evidence(zone_state()))
            .rejects(&request, error);
    }
    let server = Transfer::object()?.with(Transfer::NAME_SERVER, HOST)?;
    let unsigned = Raw::request(NAME, PROJECT)?.with(Raw::AXFR_SOURCE, &server)?;
    let proof = review(&unsigned, DnsChange::Axfr).evidence(zone_state());
    approved(&proof).rejects(&unsigned, ContractError::Intent);
    let proof = proof.without_tsig();
    let case = approved(&proof);
    let client = case.client::<Raw>(&[]);
    let _ = client.prepare(&unsigned, case.intent)?;
    let export = z::ExportRawDNSZone::request(NAME)?;
    let proof = review(&export, DnsChange::Export).evidence(zone_state());
    for bad in [
        r#"{"name":"../out","content_type":"text/plain","content":"YQ=="}"#,
        r#"{"name":"out","content_type":"text/plain","content":"not base64"}"#,
        "www IN A 192.0.2.1",
    ] {
        delivery::rejected(&export, &proof, bad)?;
    }
    Ok(())
}

#[test]
fn inbound_code_is_a_scoped_borrow_and_retry_needs_terminal_evidence() -> Result<()> {
    use reg::RetryInboundTransfer as Retry;
    let mut source = *b"fictional-value";
    {
        let guard = SecretBuffer::new(&mut source);
        let code = ok(core::str::from_utf8(guard.as_slice()));
        let request = Retry::request(NAME, PROJECT)?.with(Retry::AUTH_CODE, code)?;
        let offers = [DnsOffer::new(NAME, DnsChange::Retry, 100)];
        let proof = priced(review(&request, DnsChange::Retry), &offers);
        for state in [
            "transferring",
            "pending",
            "success",
            "future_status",
            "err_rate_limit",
        ] {
            approved(&proof.evidence(failed(state))).rejects(&request, ContractError::Intent);
        }
        let proof = proof.evidence(failed("err_invalid_authcode"));
        let other = Retry::request(NAME, PROJECT)?.with(Retry::AUTH_CODE, HELD)?;
        approved(&proof).rejects(&other, ContractError::Intent);
        Case {
            intent: Intent::default().review_dns(&proof),
            ..cx()
        }
        .rejects(&request, ContractError::Intent);
        delivery::rejected(&request, &proof, r#"{"auth_code":"fictional-value"}"#)?;
    }
    assert!(source.iter().all(|b| *b == 0));
    Ok(())
}

#[test]
fn rejected_quotes_cannot_change_domain_or_overflow_the_budget() -> Result<()> {
    let names = [NAME];
    let request = reg::RenewDomains::request(&names, 2, false)?;
    let proof = review(&request, DnsChange::Renew);
    let quote = DnsOffer::new(NAME, DnsChange::Renew, 100).years(1, 5);
    let second = DnsOffer::new(SUB, DnsChange::Renew, u128::MAX).years(1, 5);
    let currency = ok(CurrencyCode::new("EUR"));
    assert_eq!(
        proof.priced(&[quote, second], currency, 2, u128::MAX).err(),
        Some(ContractError::Limit)
    );
    assert_eq!(
        proof.priced(&[quote, quote], currency, 2, 200).err(),
        Some(ContractError::Duplicate)
    );
    assert!(proof.priced(&[quote], currency, 2, 99).is_err());
    let other = [DnsOffer::new(SUB, DnsChange::Renew, 100).years(1, 5)];
    approved(&priced(proof, &other)).rejects(&request, ContractError::Intent);
    Ok(())
}

#[test]
fn contradictory_epp_lock_and_secret_disclosure_fail_closed() -> Result<()> {
    let request = reg::UnlockDomainTransfer::request(NAME)?;
    let proof = review(&request, DnsChange::Unlock).evidence(registrar(DnsChange::Unlock));
    delivery::rejected(
        &request,
        &proof,
        &domain().replace("[]", r#"["clientTransferProhibited"]"#),
    )?;
    let request = reg::LockDomainTransfer::request(NAME)?;
    let proof = review(&request, DnsChange::Lock).evidence(registrar(DnsChange::Lock));
    delivery::rejected(&request, &proof, &domain())?;
    let code = reg::GetDomainAuthCode::request(NAME)?;
    let proof = review(&code, DnsChange::ReadSecret);
    approved(&proof.evidence(registrar(DnsChange::Unlock))).rejects(&code, ContractError::Intent);
    let unlocked = proof.evidence(registrar(DnsChange::ReadSecret));
    for reply in [
        r#"{"message":"different TLD procedure"}"#,
        r#"{"auth_code":""}"#,
        r#"{"auth_code":"fictional-value","nested":{"auth_code":"other"}}"#,
    ] {
        delivery::rejected(&code, &unlocked, reply)?;
    }
    let request = reg::GetDomain::request(NAME)?;
    let none = DnsReview::default();
    for field in [
        r#""pin":"fictional-value""#,
        r#""public_key":{"key":"fictional-value"}"#,
        r#""authorization":{"validation_token":"fictional-value"}"#,
        r#""questions":[{"answer":"fictional-value"}]"#,
    ] {
        delivery::rejected(
            &request,
            &none,
            &domain().replace(r#""epp_code":[]"#, field),
        )?;
    }
    Ok(())
}

#[test]
fn scope_srn_and_filter_changes_are_not_the_selected_zone() -> Result<()> {
    let request =
        z::ListDNSZones::request(NAME, SUB)?.with(z::ListDNSZones::PROJECT_ID, PROJECT)?;
    let none = DnsReview::default();
    for item in [
        zone(""),
        zone("dev").replace(PROJECT, OTHER),
        zone("dev").replace("dns-zones/dev.", "dns-zones/other."),
        zone("dev").replace(r#""subdomain":"dev""#, r#""subdomain":"prod""#),
    ] {
        delivery::rejected(&request, &none, &page("dns_zones", &item))?;
    }
    let request =
        z::ListDNSZoneRecords::request(NAME, "www")?.with(z::ListDNSZoneRecords::TYPE_, "A")?;
    let proof = review(&request, DnsChange::Inspect).evidence(zone_state());
    for record in [
        RECORD.replace("www", "other"),
        RECORD.replace("192.0.2.1", "not-an-ip"),
        RECORD.replace("600", "2147483648"),
        RECORD.replace("www", NAME),
    ] {
        delivery::rejected(&request, &proof, &page("records", &record))?;
    }
    let request = reg::GetContact::request(CONTACT)?;
    for item in [
        contact().replace(CONTACT, OTHER),
        contact().replace(PROJECT, OTHER),
        contact().replace(ORG, OTHER),
    ] {
        delivery::rejected(&request, &none, &item)?;
    }
    Ok(())
}

#[test]
fn nameservers_and_child_glue_require_a_parent_and_distinct_addresses() -> Result<()> {
    for (name, addresses, error) in [
        (
            "otherexample.test",
            &["192.0.2.1"][..],
            ContractError::Scope,
        ),
        (HOST, &["::ffff:127.0.0.1"], ContractError::Value),
        (HOST, &["169.254.1.1"], ContractError::Value),
        (
            HOST,
            &["192.0.2.1", "::ffff:192.0.2.1"],
            ContractError::Duplicate,
        ),
    ] {
        let request = reg::CreateDomainHost::request(NAME, name, addresses)?;
        approved(
            &review(&request, DnsChange::CreateHost).evidence(registrar(DnsChange::CreateHost)),
        )
        .rejects(&request, error);
    }
    let first = z::NameserverInput::object()?.with(z::NameserverInput::NAME, HOST)?;
    let ns = [&first];
    let request = z::UpdateDNSZoneNameservers::request(NAME, &ns)?;
    let proof = review(&request, DnsChange::Delegate).evidence(zone_state());
    approved(&proof).rejects(&request, ContractError::Intent);
    approved(&proof.coordinate_ds()).rejects(&request, ContractError::Missing);
    let request = reg::UpdateDomainHost::request(NAME, HOST, &["192.0.2.1"])?;
    let proof = review(&request, DnsChange::UpdateHost).evidence(registrar(DnsChange::UpdateHost));
    delivery::rejected(&request, &proof, &host().replace("192.0.2.1", "192.0.2.2"))?;
    Ok(())
}

#[test]
fn certificate_material_stays_bound_to_the_approved_zone() -> Result<()> {
    let request = z::GetSSLCertificate::request(NAME)?;
    let proof = review(&request, DnsChange::ReadSecret).evidence(zone_state());
    let cert = r#"{"dns_zone":"example.test","srn":"srn://domain.scw.eu/dns-zones/example.test/ssl-certificate","status":"success","private_key":"fictional-value","certificate_chain":"synthetic-only"}"#;
    let _ = run(
        &proof,
        z::GetSSLCertificate::request(NAME)?,
        Method::Get,
        &format!("ssl-certificates/{NAME}"),
        None,
        cert,
    );
    for changed in [
        cert.replace(NAME, SUB),
        cert.replace("dns-zones/example", "dns-zones/other"),
        cert.replace("private_key", "missing"),
        cert.replace("synthetic-only", ""),
    ] {
        delivery::rejected(&request, &proof, &changed)?;
    }
    Ok(())
}

#[test]
fn wrong_authority_or_route_never_reaches_a_transport() -> Result<()> {
    use crate::identity::Zone;
    assert!(reg::GetDomain::route(Locality::Zonal(Zone::FrPar1)).is_err());
    let request = reg::GetDomain::request(NAME)?;
    let client = cx().client::<crate::control::account::v3::project::GetProject>(&[]);
    assert_eq!(
        client.prepare(&request, cx().intent).err(),
        Some(ContractError::Route)
    );
    assert!(client.transport.is_complete());
    Ok(())
}
