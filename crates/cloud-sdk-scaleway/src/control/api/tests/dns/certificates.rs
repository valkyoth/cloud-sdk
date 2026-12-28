use super::*;

const FILE: &str = r#"{"name":"example.test.zone","content_type":"text/plain","content":"d3d3IDYwMCBJTiBBIDE5Mi4wLjIuMQo="}"#;

#[test]
fn raw_zone_is_a_json_file_not_a_fetch_or_raw_stream() -> Result<()> {
    let path = format!("dns-zones/{NAME}/raw");
    let export = || z::ExportRawDNSZone::request(NAME)?.with(z::ExportRawDNSZone::FORMAT, "bind");
    let response = run(
        &review(&export()?, DnsChange::Export).evidence(zone_state()),
        export()?,
        Method::Get,
        &format!("{path}?format=bind"),
        None,
        FILE,
    );
    let mut scratch = [1; 128];
    response.with_dns_zone_file(&mut scratch, |text| {
        assert_eq!(text, "www 600 IN A 192.0.2.1\n")
    })?;
    assert_eq!(scratch, [0; 128]);
    let mut short = [1; 4];
    assert!(response.with_dns_zone_file(&mut short, |_| ()).is_err());
    assert_eq!(short, [0; 4]);
    let source = z::ImportRawDNSZoneRequestBindSource::object()?.with(
        z::ImportRawDNSZoneRequestBindSource::CONTENT,
        "www 600 IN A 192.0.2.1\n",
    )?;
    let import = || {
        z::ImportRawDNSZone::request(NAME, PROJECT)?.with(z::ImportRawDNSZone::BIND_SOURCE, &source)
    };
    let _ = run(
        &review(&import()?, DnsChange::Import).evidence(zone_state()),
        import()?,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","bind_source":{{"content":"www 600 IN A 192.0.2.1\n"}}}}"#
        )),
        &format!(r#"{{"records":[{RECORD}]}}"#),
    );
    Ok(())
}

#[test]
fn provider_import_and_tsig_lifecycle_are_explicit() -> Result<()> {
    let source = z::ImportProviderDNSZoneRequestOnlineV1::object()?
        .with(z::ImportProviderDNSZoneRequestOnlineV1::TOKEN, HELD)?;
    let import = || z::ImportProviderDNSZone::request(NAME, &source);
    let _ = run(
        &review(&import()?, DnsChange::ProviderImport).evidence(zone_state()),
        import()?,
        Method::Post,
        &format!("dns-zones/{NAME}/import-provider"),
        Some(r#"{"online_v1":{"token":"fictional-value"}}"#),
        &format!(r#"{{"records":[{RECORD}]}}"#),
    );
    let path = format!("dns-zones/{NAME}/tsig-key");
    let get = || z::GetDNSZoneTsigKey::request(NAME);
    let _ = run(
        &review(&get()?, DnsChange::ReadSecret).evidence(zone_state()),
        get()?,
        Method::Get,
        &path,
        None,
        r#"{"name":"example.test.","key":"fictional-value","algorithm":"hmac-sha256"}"#,
    );
    let delete = || z::DeleteDNSZoneTsigKey::request(NAME);
    let _ = run(
        &review(&delete()?, DnsChange::DeleteTsig).evidence(zone_state()),
        delete()?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn signed_axfr_is_provider_request_data_only() -> Result<()> {
    use z::ImportRawDNSZoneRequestAXFRSource as Transfer;
    use z::ImportRawDNSZoneRequestTsigKey as Tsig;
    let key = Tsig::object()?
        .with(Tsig::NAME, "example.test.")?
        .with(Tsig::KEY, HELD)?
        .with(Tsig::ALGORITHM, "hmac-sha256")?;
    let source = Transfer::object()?
        .with(Transfer::NAME_SERVER, "ns.example.test")?
        .with(Transfer::TSIG_KEY, &key)?;
    let import = || {
        z::ImportRawDNSZone::request(NAME, PROJECT)?.with(z::ImportRawDNSZone::AXFR_SOURCE, &source)
    };
    let body = format!(
        r#"{{"project_id":"{PROJECT}","axfr_source":{{"name_server":"ns.example.test","tsig_key":{{"name":"example.test.","key":"fictional-value","algorithm":"hmac-sha256"}}}}}}"#
    );
    let _ = run(
        &review(&import()?, DnsChange::Axfr).evidence(zone_state()),
        import()?,
        Method::Post,
        &format!("dns-zones/{NAME}/raw"),
        Some(&body),
        &format!(r#"{{"records":[{RECORD}]}}"#),
    );
    Ok(())
}

#[test]
fn issue_list_retrieve_delete_tls_certificate() -> Result<()> {
    let path = format!("ssl-certificates/{NAME}");
    let cert = r#"{"dns_zone":"example.test","alternative_dns_zones":["dev.example.test"],"status":"success","private_key":"synthetic-only","certificate_chain":"synthetic-only"}"#;
    let alt = [SUB];
    let create = || {
        z::CreateSSLCertificate::request(NAME)?
            .with(z::CreateSSLCertificate::ALTERNATIVE_DNS_ZONES, &alt)
    };
    let _ = run(
        &review(&create()?, DnsChange::Issue).evidence(zone_state()),
        create()?,
        Method::Post,
        "ssl-certificates",
        Some(r#"{"dns_zone":"example.test","alternative_dns_zones":["dev.example.test"]}"#),
        r#"{"dns_zone":"example.test","alternative_dns_zones":["dev.example.test"],"status":"pending"}"#,
    );
    let list = || {
        z::ListSSLCertificates::request(NAME)?
            .with(z::ListSSLCertificates::PAGE, 1)?
            .with(z::ListSSLCertificates::PROJECT_ID, PROJECT)
    };
    let _ = run(
        &review(&list()?, DnsChange::ReadSecret),
        list()?,
        Method::Get,
        &format!("ssl-certificates?dns_zone={NAME}&page=1&project_id={PROJECT}"),
        None,
        &page("certificates", cert),
    );
    let fetch = || z::GetSSLCertificate::request(NAME);
    let _ = run(
        &review(&fetch()?, DnsChange::ReadSecret).evidence(zone_state()),
        fetch()?,
        Method::Get,
        &path,
        None,
        cert,
    );
    let delete = || z::DeleteSSLCertificate::request(NAME);
    let _ = run(
        &review(&delete()?, DnsChange::DeleteCertificate).evidence(zone_state()),
        delete()?,
        Method::Delete,
        &path,
        None,
        "{}",
    );
    Ok(())
}
