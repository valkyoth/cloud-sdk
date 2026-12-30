use super::*;
use z::{
    RecordChangeAddInput as Add, RecordChangeClearInput as Clear,
    RecordChangeDeleteInput as Delete, RecordChangeInput as Change, RecordChangeSetInput as Set,
    RecordIdentifierInput as Id, RecordInput as Entry, UpdateDNSZoneRecords as Edit,
};

fn item<'a>(name: &'a str, kind: &'a str, data: &'a str) -> Result<Record<'a, Entry>> {
    Entry::object()?
        .with(Entry::NAME, name)?
        .with(Entry::TYPE_, kind)?
        .with(Entry::DATA, data)?
        .with(Entry::TTL, 600)
}

#[test]
fn active_records_filters_and_clear_are_separate_exchanges() -> Result<()> {
    let path = format!("dns-zones/{NAME}/records");
    let list = || {
        z::ListDNSZoneRecords::request(NAME, "www")?
            .with(z::ListDNSZoneRecords::ID, ITEM)?
            .with(z::ListDNSZoneRecords::TYPE_, "A")?
            .with(z::ListDNSZoneRecords::PAGE, 1)?
            .with(z::ListDNSZoneRecords::PROJECT_ID, PROJECT)
    };
    let result = RECORD.replace(r#""data":"#, &format!(r#""id":"{ITEM}","data":"#));
    let _ = run(
        &review(&list()?, DnsChange::Inspect).evidence(zone_state()),
        list()?,
        Method::Get,
        &format!("{path}?project_id={PROJECT}&page=1&name=www&type=A&id={ITEM}"),
        None,
        &page("records", &result),
    );
    let clear = || z::ClearDNSZoneRecords::request(NAME);
    let _ = run(
        &review(&clear()?, DnsChange::Clear).evidence(zone_state()),
        clear()?,
        Method::Delete,
        &path,
        None,
        "{}",
    );
    Ok(())
}

#[test]
fn record_targets_preserve_case_and_underscores_without_relaxing_owners() -> Result<()> {
    let request =
        || z::ListDNSZoneRecords::request(NAME, "www")?.with(z::ListDNSZoneRecords::TYPE_, "CNAME");
    let query = request()?;
    let proof = review(&query, DnsChange::Inspect).evidence(zone_state());
    let record = RECORD.replace("\"A\"", "\"CNAME\"");
    let answer = |target| page("records", &record.replace("192.0.2.1", target));
    let _ = run(
        &proof,
        request()?,
        Method::Get,
        &format!("dns-zones/{NAME}/records?name=www&type=CNAME"),
        None,
        &answer("_Token._domainkey.Example.TEST."),
    );
    for bad in [
        "-host.test",
        "abc..test",
        "bad name",
        "*.test",
        "bad/test",
        "abc..",
    ] {
        delivery::rejected(&query, &proof, &answer(bad))?;
    }
    delivery::rejected(&query, &proof, &answer("valid.test").replace("www", "WWW"))?;
    Ok(())
}

#[test]
fn ordered_bulk_clear_add_set_and_delete_with_both_selectors() -> Result<()> {
    let wipe = Clear::object()?;
    let clear = Change::object()?.with(Change::CLEAR, &wipe)?;
    let a = item("www", "A", "192.0.2.1")?;
    let b = item("www", "A", "192.0.2.2")?;
    let original = [&a];
    let updated = [&b];
    let add = Add::object()?.with(Add::RECORDS, &original)?;
    let first = Change::object()?.with(Change::ADD, &add)?;
    let filter = Id::object()?.with(Id::NAME, "www")?.with(Id::TYPE_, "A")?;
    let set = Set::object()?
        .with(Set::ID_FIELDS, &filter)?
        .with(Set::RECORDS, &updated)?;
    let second = Change::object()?.with(Change::SET, &set)?;
    let selector = Id::object()?
        .with(Id::NAME, "www")?
        .with(Id::TYPE_, "A")?
        .with(Id::DATA, "192.0.2.2")?;
    let remove = Delete::object()?.with(Delete::ID_FIELDS, &selector)?;
    let last = Change::object()?.with(Change::DELETE, &remove)?;
    let changes = [&clear, &first, &second, &last];
    let submit = || {
        Edit::request(NAME, &changes, true)?
            .with(Edit::SERIAL, 0)?
            .with(Edit::RETURN_ALL_RECORDS, true)
    };
    let body = concat!(
        r#"{"changes":[{"clear":{}},{"add":{"records":[{"data":"192.0.2.1","name":"www","ttl":600,"type":"A"}]}},"#,
        r#"{"set":{"id_fields":{"name":"www","type":"A"},"records":[{"data":"192.0.2.2","name":"www","ttl":600,"type":"A"}]}},"#,
        r#"{"delete":{"id_fields":{"name":"www","type":"A","data":"192.0.2.2"}}}],"return_all_records":true,"disallow_new_zone_creation":true,"serial":0}"#
    );
    let _ = run(
        &review(&submit()?, DnsChange::Edit)
            .evidence(zone_state())
            .override_serial()
            .clear_records()
            .replace_records(),
        submit()?,
        Method::Patch,
        &format!("dns-zones/{NAME}/records"),
        Some(body),
        r#"{"records":[]}"#,
    );
    let key = Delete::object()?.with(Delete::ID, ITEM)?;
    let remove = Change::object()?.with(Change::DELETE, &key)?;
    let batch = [&remove];
    let by_id = || Edit::request(NAME, &batch, true);
    let req = by_id()?;
    let proof = review(&req, DnsChange::Edit).evidence(zone_state());
    approved(&proof).rejects(&req, ContractError::Intent);
    let _ = run(
        &proof.replace_records(),
        by_id()?,
        Method::Patch,
        &format!("dns-zones/{NAME}/records"),
        Some(
            r#"{"changes":[{"delete":{"id":"66666666-6666-4666-8666-666666666666"}}],"disallow_new_zone_creation":true}"#,
        ),
        r#"{"records":[]}"#,
    );
    let invalid = [&clear, &remove];
    let req = Edit::request(NAME, &invalid, true)?;
    approved(
        &review(&req, DnsChange::Edit)
            .evidence(zone_state())
            .clear_records()
            .replace_records(),
    )
    .rejects(&req, ContractError::Combination);
    Ok(())
}

#[test]
fn supported_record_data_and_cname_exclusivity() -> Result<()> {
    for (kind, data) in [
        ("A", "192.0.2.1"),
        ("AAAA", "2001:db8::1"),
        ("CNAME", "www.example.test."),
        ("CNAME", "_AbC.acm-validations.AWS."),
        ("CAA", "0 issue ca.example.test"),
        ("DNAME", "alias.example.test."),
        ("HTTPS", "1 . alpn=h2"),
        ("MX", "10 mail.example.test."),
        ("NAPTR", r#"10 100 "s" "SIP+D2U" "" srv.example.test."#),
        ("NS", "ns.example.test."),
        ("SRV", "20 443 srv.example.test."),
        ("SVCB", "1 target.example.test."),
        (
            "TLSA",
            "3 1 1 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        ),
        ("TXT", "text record"),
    ] {
        let record = item("service", kind, data)?;
        let records = [&record];
        let add = Add::object()?.with(Add::RECORDS, &records)?;
        let action = Change::object()?.with(Change::ADD, &add)?;
        let changes = [&action];
        let req = Edit::request(NAME, &changes, true)?;
        let proof = review(&req, DnsChange::Edit).evidence(zone_state());
        let client = approved(&proof).client::<Edit>(&[]);
        let _ = client.prepare(&req, approved(&proof).intent)?;
    }
    let alias = item("www", "CNAME", "alias.example.test.")?;
    let address = item("www", "A", "192.0.2.1")?;
    let records = [&alias, &address];
    let add = Add::object()?.with(Add::RECORDS, &records)?;
    let action = Change::object()?.with(Change::ADD, &add)?;
    let changes = [&action];
    let req = Edit::request(NAME, &changes, true)?;
    approved(&review(&req, DnsChange::Edit).evidence(zone_state()))
        .rejects(&req, ContractError::Combination);
    Ok(())
}

#[test]
fn misbound_rrset_and_wrong_family_fail_before_dispatch() -> Result<()> {
    for (name, kind, data, error) in [
        ("www.example.test", "A", "192.0.2.1", ContractError::Scope),
        ("www", "A", "2001:db8::1", ContractError::Value),
        ("www", "AAAA", "192.0.2.1", ContractError::Value),
        ("", "CNAME", "alias.example.test.", ContractError::Value),
        ("service", "A", "192.0.2.1", ContractError::Scope),
        ("www", "unknown", "value", ContractError::Value),
    ] {
        let value = item(name, kind, data)?;
        let list = [&value];
        let id = Id::object()?.with(Id::NAME, "www")?.with(Id::TYPE_, "A")?;
        let set = Set::object()?
            .with(Set::ID_FIELDS, &id)?
            .with(Set::RECORDS, &list)?;
        let change = Change::object()?.with(Change::SET, &set)?;
        let changes = [&change];
        let req = Edit::request(NAME, &changes, true)?;
        approved(
            &review(&req, DnsChange::Edit)
                .evidence(zone_state())
                .replace_records(),
        )
        .rejects(&req, error);
    }
    Ok(())
}

#[test]
fn http_routing_is_data_in_a_single_patch_and_requires_provider_consent() -> Result<()> {
    use z::RecordHTTPServiceConfigInput as Http;
    let config = Http::object()?
        .with(Http::IPS, &["192.0.2.1", "192.0.2.2"])?
        .with(Http::URL, "https://www.example.test/ready")?
        .with(Http::MUST_CONTAIN, "healthy")?
        .with(Http::STRATEGY, "all")?;
    let value = item("www", "A", "192.0.2.1")?.with(Entry::HTTP_SERVICE_CONFIG, &config)?;
    let records = [&value];
    let add = Add::object()?.with(Add::RECORDS, &records)?;
    let change = Change::object()?.with(Change::ADD, &add)?;
    let changes = [&change];
    let request = || Edit::request(NAME, &changes, true);
    let sample = request()?;
    let proof = review(&sample, DnsChange::Edit).evidence(zone_state());
    approved(&proof).rejects(&sample, ContractError::Intent);
    let wire = r#"{"data":"192.0.2.1","name":"www","ttl":600,"type":"A","http_service_config":{"ips":["192.0.2.1","192.0.2.2"],"must_contain":"healthy","url":"https://www.example.test/ready","strategy":"all"}}"#;
    let _ = run(
        &proof.provider_checks(),
        request()?,
        Method::Patch,
        &format!("dns-zones/{NAME}/records"),
        Some(&format!(
            r#"{{"changes":[{{"add":{{"records":[{wire}]}}}}],"disallow_new_zone_creation":true}}"#
        )),
        &format!(r#"{{"records":[{wire}]}}"#),
    );
    for url in [
        "https://user@example.test/",
        "https://www.example.test/#bad",
        "file:///tmp/other",
    ] {
        let rule = Http::object()?
            .with(Http::IPS, &["192.0.2.1"])?
            .with(Http::URL, url)?;
        let value = item("www", "A", "192.0.2.1")?.with(Entry::HTTP_SERVICE_CONFIG, &rule)?;
        let records = [&value];
        let add = Add::object()?.with(Add::RECORDS, &records)?;
        let change = Change::object()?.with(Change::ADD, &add)?;
        let changes = [&change];
        let req = Edit::request(NAME, &changes, true)?;
        approved(
            &review(&req, DnsChange::Edit)
                .evidence(zone_state())
                .provider_checks(),
        )
        .rejects(&req, ContractError::Value);
    }
    Ok(())
}

#[test]
fn views_require_network_addresses_and_the_selected_family() -> Result<()> {
    use z::{RecordViewConfigInput as Views, RecordViewConfigViewInput as ViewRule};
    for (subnet, data, valid) in [
        ("192.0.2.0/24", "filtered.example.test.", true),
        ("192.0.2.1/24", "filtered.example.test.", false),
        ("2001:db8::/129", "filtered.example.test.", false),
        ("2001:db8::/64", "not a DNS target", false),
    ] {
        let rule = ViewRule::object()?
            .with(ViewRule::SUBNET, subnet)?
            .with(ViewRule::DATA, data)?;
        let rules = [&rule];
        let config = Views::object()?.with(Views::VIEWS, &rules)?;
        let value =
            item("www", "CNAME", "alias.example.test.")?.with(Entry::VIEW_CONFIG, &config)?;
        let records = [&value];
        let add = Add::object()?.with(Add::RECORDS, &records)?;
        let change = Change::object()?.with(Change::ADD, &add)?;
        let changes = [&change];
        let req = Edit::request(NAME, &changes, true)?;
        let proof = review(&req, DnsChange::Edit).evidence(zone_state());
        let client = approved(&proof).client::<Edit>(&[]);
        assert_eq!(client.prepare(&req, approved(&proof).intent).is_ok(), valid);
    }
    Ok(())
}

#[test]
fn schema_routing_is_distinct_from_health_checks() -> Result<()> {
    use z::{
        RecordGeoIPConfigInput as Geo, RecordGeoIPConfigMatchInput as Rule,
        RecordWeightedConfigInput as Weights, RecordWeightedConfigWeightedIPInput as Ip,
    };
    let ip = Ip::object()?
        .with(Ip::IP, "192.0.2.1")?
        .with(Ip::WEIGHT, 10)?;
    let ips = [&ip];
    let weights = Weights::object()?.with(Weights::WEIGHTED_IPS, &ips)?;
    let group = Rule::object()?
        .with(Rule::COUNTRIES, &["FR", "IT"])?
        .with(Rule::DATA, "192.0.2.2")?;
    let matches = [&group];
    let geo = Geo::object()?
        .with(Geo::DEFAULT_, "192.0.2.1")?
        .with(Geo::MATCHES, &matches)?;
    for value in [
        item("www", "A", "192.0.2.1")?.with(Entry::WEIGHTED_CONFIG, &weights)?,
        item("www", "A", "192.0.2.1")?.with(Entry::GEO_IP_CONFIG, &geo)?,
    ] {
        let records = [&value];
        let add = Add::object()?.with(Add::RECORDS, &records)?;
        let change = Change::object()?.with(Change::ADD, &add)?;
        let changes = [&change];
        let request = Edit::request(NAME, &changes, true)?;
        let proof = review(&request, DnsChange::Edit).evidence(zone_state());
        approved(&proof.provider_checks()).rejects(&request, ContractError::Intent);
        let accepted = proof.schema_routing();
        let client = approved(&accepted).client::<Edit>(&[]);
        let _ = client.prepare(&request, approved(&accepted).intent)?;
    }
    Ok(())
}

#[test]
fn serial_creation_and_clear_have_separate_flags_and_bounded_changes() -> Result<()> {
    let wipe = Clear::object()?;
    let action = Change::object()?.with(Change::CLEAR, &wipe)?;
    let changes = [&action];
    let request = Edit::request(SUB, &changes, false)?.with(Edit::SERIAL, 0)?;
    let proof = review(&request, DnsChange::Edit).evidence(DnsEvidence::Parent { zone: NAME });
    for deny in [
        proof.clear_records().allow_creation(),
        proof.clear_records().override_serial(),
        proof.allow_creation().override_serial(),
    ] {
        approved(&deny).rejects(&request, ContractError::Intent);
    }
    let many = [&action; 257];
    let invalid = Edit::request(NAME, &many, true)?;
    approved(
        &review(&invalid, DnsChange::Edit)
            .evidence(zone_state())
            .clear_records(),
    )
    .rejects(&invalid, ContractError::Limit);
    Ok(())
}

#[test]
fn explicit_new_child_needs_managed_parent_and_exact_nullable_flags() -> Result<()> {
    let value = item("www", "A", "192.0.2.1")?;
    let records = [&value];
    let add = Add::object()?.with(Add::RECORDS, &records)?;
    let change = Change::object()?.with(Change::ADD, &add)?;
    let changes = [&change];
    let submit = || Edit::request(SUB, &changes, false)?.with_null(Edit::RETURN_ALL_RECORDS);
    let req = submit()?;
    let proof = review(&req, DnsChange::Edit).allow_creation();
    approved(&proof.evidence(zone_state())).rejects(&req, ContractError::Intent);
    approved(&proof.evidence(DnsEvidence::Parent { zone: "ample.test" }))
        .rejects(&req, ContractError::Scope);
    let approved_child = proof.evidence(DnsEvidence::Parent { zone: NAME });
    let omitted = Edit::request(SUB, &changes, false)?;
    approved(&approved_child).rejects(&omitted, ContractError::Intent);
    let body = format!(
        r#"{{"changes":[{{"add":{{"records":[{RECORD}]}}}}],"return_all_records":null,"disallow_new_zone_creation":false}}"#
    );
    let _ = run(
        &approved_child,
        submit()?,
        Method::Patch,
        &format!("dns-zones/{SUB}/records"),
        Some(&body),
        &format!(r#"{{"records":[{RECORD}]}}"#),
    );
    Ok(())
}
