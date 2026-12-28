use super::*;

#[test]
fn tld_offers_search_and_renewal_limits() -> Result<()> {
    let query = reg::ListTlds::request()?
        .with(reg::ListTlds::TLDS, &["test", "net"])?
        .with(reg::ListTlds::PAGE_SIZE, 10)?;
    let _ = read(
        query,
        "tlds?tlds=test&tlds=net&page_size=10",
        &page("tlds", tld()),
    );
    let search = reg::SearchAvailableDomains::request(&["example", "other"], true, true)?
        .with(reg::SearchAvailableDomains::TLDS, &["test", "net"])?;
    let result = format!(r#"{{"domain":"{NAME}","available":true,"tld":{}}}"#, tld());
    let _ = read(
        search,
        "search-domains?domains=example&domains=other&tlds=test&tlds=net&strict_search=true&include_exact_match=true",
        &format!(r#"{{"available_domains":[{result}],"exact_match_domain":{result}}}"#),
    );
    let renewable = reg::ListRenewableDomains::request()?
        .with(reg::ListRenewableDomains::PROJECT_ID, PROJECT)?;
    let observed = format!(
        r#"{{"domain":"{NAME}","organization_id":"{ORG}","project_id":"{PROJECT}","status":"renewable","renewable_duration_in_years":5,"expired_at":"{START}","limit_renew_at":"{END}","tld":{}}}"#,
        tld()
    );
    let _ = read(
        renewable,
        &format!("renewable-domains?project_id={PROJECT}"),
        &page("domains", &observed),
    );
    Ok(())
}

#[test]
fn internal_and_external_domain_ownership() -> Result<()> {
    let request = reg::ListDomains::request()?
        .with(reg::ListDomains::DOMAIN, NAME)?
        .with(reg::ListDomains::PROJECT_ID, PROJECT)?
        .with(reg::ListDomains::IS_EXTERNAL, false)?;
    let _ = read(
        request,
        &format!("domains?project_id={PROJECT}&is_external=false&domain={NAME}"),
        &page(
            "domains",
            &domain().replace("auto_renew_status", "dnssec_status"),
        ),
    );
    let expanded = domain().replace(
        r#""epp_code":[]"#,
        &format!(
            r#""dns_zones":[{}],"owner_contact":{}"#,
            zone(""),
            contact()
        ),
    );
    let _ = read(
        reg::GetDomain::request(NAME)?,
        &format!("domains/{NAME}"),
        &expanded,
    );
    let add = || reg::RegisterExternalDomain::request(NAME, PROJECT);
    let _ = run(
        &review(&add()?, DnsChange::Register),
        add()?,
        Method::Post,
        "external-domains",
        Some(&format!(
            r#"{{"domain":"{NAME}","project_id":"{PROJECT}"}}"#
        )),
        &format!(
            r#"{{"domain":"{NAME}","project_id":"{PROJECT}","organization_id":"{ORG}","validation_token":"fictional-value"}}"#
        ),
    );
    let remove = || reg::DeleteExternalDomain::request(NAME);
    let _ = run(
        &review(&remove()?, DnsChange::RemoveExternal)
            .evidence(registrar(DnsChange::RemoveExternal))
            .coordinate_ds(),
        remove()?,
        Method::Delete,
        &format!("external-domains/{NAME}"),
        None,
        "{}",
    );
    Ok(())
}

#[test]
fn host_glue_lifecycle() -> Result<()> {
    let path = format!("domains/{NAME}/hosts");
    let entry = format!("{path}/{HOST}");
    let add = || reg::CreateDomainHost::request(NAME, HOST, &["192.0.2.1"]);
    let _ = run(
        &review(&add()?, DnsChange::CreateHost).evidence(registrar(DnsChange::CreateHost)),
        add()?,
        Method::Post,
        &path,
        Some(r#"{"name":"ns.example.test","ips":["192.0.2.1"]}"#),
        &host(),
    );
    let _ = read(
        reg::ListDomainHosts::request(NAME)?.with(reg::ListDomainHosts::PAGE, 1)?,
        &format!("{path}?page=1"),
        &page("hosts", &host()),
    );
    let update = || reg::UpdateDomainHost::request(NAME, HOST, &["2001:db8::1"]);
    let _ = run(
        &review(&update()?, DnsChange::UpdateHost).evidence(registrar(DnsChange::UpdateHost)),
        update()?,
        Method::Patch,
        &entry,
        Some(r#"{"ips":["2001:db8::1"]}"#),
        &host().replace("192.0.2.1", "2001:db8::1"),
    );
    let delete = || reg::DeleteDomainHost::request(NAME, HOST);
    let _ = run(
        &review(&delete()?, DnsChange::DeleteHost).evidence(registrar(DnsChange::DeleteHost)),
        delete()?,
        Method::Delete,
        &entry,
        None,
        &host().replace("active", "deleting"),
    );
    Ok(())
}

#[test]
fn transfer_lock_code_and_unlock_are_never_combined() -> Result<()> {
    let path = format!("domains/{NAME}");
    let unlock = || reg::UnlockDomainTransfer::request(NAME);
    let _ = run(
        &review(&unlock()?, DnsChange::Unlock).evidence(registrar(DnsChange::Unlock)),
        unlock()?,
        Method::Post,
        &format!("{path}/unlock-transfer"),
        Some("{}"),
        &domain(),
    );
    let get = || reg::GetDomainAuthCode::request(NAME);
    let _ = run(
        &review(&get()?, DnsChange::ReadSecret).evidence(registrar(DnsChange::ReadSecret)),
        get()?,
        Method::Get,
        &format!("{path}/auth-code"),
        None,
        r#"{"auth_code":"fictional-value"}"#,
    );
    let lock = || reg::LockDomainTransfer::request(NAME);
    let _ = run(
        &review(&lock()?, DnsChange::Lock).evidence(registrar(DnsChange::Lock)),
        lock()?,
        Method::Post,
        &format!("{path}/lock-transfer"),
        Some("{}"),
        &domain().replace("[]", r#"["clientTransferProhibited"]"#),
    );
    Ok(())
}
