use super::*;

#[test]
fn zone_filters_and_child_ownership() -> Result<()> {
    let request = z::ListDNSZones::request(NAME, SUB)?
        .with(z::ListDNSZones::PROJECT_ID, PROJECT)?
        .with(z::ListDNSZones::PAGE_SIZE, 10)?
        .with(z::ListDNSZones::DNS_ZONES, &[NAME, SUB])?;
    let _ = read(
        request,
        &format!(
            "dns-zones?project_id={PROJECT}&page_size=10&domain={NAME}&dns_zone={SUB}&dns_zones={NAME}&dns_zones={SUB}"
        ),
        &page("dns_zones", &zone("dev")),
    );
    let build = || z::CreateDNSZone::request(NAME, "dev", PROJECT);
    let _ = run(
        &review(&build()?, DnsChange::CreateZone),
        build()?,
        Method::Post,
        "dns-zones",
        Some(&format!(
            r#"{{"domain":"{NAME}","subdomain":"dev","project_id":"{PROJECT}"}}"#
        )),
        &zone("dev"),
    );
    let delete = || z::DeleteDNSZone::request(NAME, PROJECT);
    let _ = run(
        &review(&delete()?, DnsChange::DeleteZone).evidence(zone_state()),
        delete()?,
        Method::Delete,
        &format!("dns-zones/{NAME}?project_id={PROJECT}"),
        None,
        "{}",
    );
    Ok(())
}

#[test]
fn clone_rename_and_refresh_are_separate_actions() -> Result<()> {
    let path = format!("dns-zones/{NAME}");
    let copy = || z::CloneDNSZone::request(NAME, SUB, true, PROJECT);
    let _ = run(
        &review(&copy()?, DnsChange::Overwrite).evidence(zone_state()),
        copy()?,
        Method::Post,
        &format!("{path}/clone"),
        Some(&format!(
            r#"{{"dest_dns_zone":"{SUB}","overwrite":true,"project_id":"{PROJECT}"}}"#
        )),
        &zone("dev"),
    );
    let rename = || z::UpdateDNSZone::request(NAME, SUB, PROJECT);
    let _ = run(
        &review(&rename()?, DnsChange::Rename).evidence(zone_state()),
        rename()?,
        Method::Patch,
        &path,
        Some(&format!(
            r#"{{"new_dns_zone":"{SUB}","project_id":"{PROJECT}"}}"#
        )),
        &zone("dev"),
    );
    let refresh = || z::RefreshDNSZone::request(NAME, true, false);
    let _ = run(
        &review(&refresh()?, DnsChange::Recreate).evidence(zone_state()),
        refresh()?,
        Method::Post,
        &format!("{path}/refresh"),
        Some(r#"{"recreate_dns_zone":true,"recreate_sub_dns_zone":false}"#),
        &format!(r#"{{"dns_zones":[{}]}}"#, zone("")),
    );
    Ok(())
}

#[test]
fn zone_versions_have_a_different_path_from_the_active_zone() -> Result<()> {
    let version = format!(r#"{{"id":"{VERSION}","created_at":"{START}"}}"#);
    let _ = read(
        z::ListDNSZoneVersions::request(NAME)?.with(z::ListDNSZoneVersions::PAGE, 1)?,
        &format!("dns-zones/{NAME}/versions?page=1"),
        &page("versions", &version),
    );
    let path = format!("dns-zones/version/{VERSION}");
    let history = || {
        z::ListDNSZoneVersionRecords::request(VERSION)?
            .with(z::ListDNSZoneVersionRecords::PAGE_SIZE, 100)
    };
    let _ = run(
        &review(&history()?, DnsChange::Inspect).evidence(archive()),
        history()?,
        Method::Get,
        &format!("{path}?page_size=100"),
        None,
        &page("records", RECORD),
    );
    let diff = || z::GetDNSZoneVersionDiff::request(VERSION);
    let _ = run(
        &review(&diff()?, DnsChange::Inspect).evidence(archive()),
        diff()?,
        Method::Get,
        &format!("{path}/diff"),
        None,
        &format!(r#"{{"changes":[{{"add":{{"records":[{RECORD}]}}}}]}}"#),
    );
    let restore = || z::RestoreDNSZoneVersion::request(VERSION);
    let _ = run(
        &review(&restore()?, DnsChange::Restore).evidence(archive()),
        restore()?,
        Method::Post,
        &format!("{path}/restore"),
        Some("{}"),
        "{}",
    );
    Ok(())
}

#[test]
fn listed_then_replaced_nameservers_keep_the_glue() -> Result<()> {
    let path = format!("dns-zones/{NAME}/nameservers");
    let list = z::ListDNSZoneNameservers::request(NAME)?
        .with(z::ListDNSZoneNameservers::PROJECT_ID, PROJECT)?;
    let ns = r#"{"ns":[{"name":"ns.example.test","ip":["192.0.2.1"]},{"name":"ns2.example.net"}]}"#;
    let _ = read(list, &format!("{path}?project_id={PROJECT}"), ns);
    let first = z::NameserverInput::object()?
        .with(z::NameserverInput::NAME, HOST)?
        .with(z::NameserverInput::IP, &["192.0.2.1"])?;
    let second = z::NameserverInput::object()?.with(z::NameserverInput::NAME, "ns2.example.net")?;
    let items = [&first, &second];
    let update = || z::UpdateDNSZoneNameservers::request(NAME, &items);
    let _ = run(
        &review(&update()?, DnsChange::Delegate)
            .coordinate_ds()
            .evidence(zone_state()),
        update()?,
        Method::Put,
        &path,
        Some(ns),
        ns,
    );
    Ok(())
}

#[test]
fn split_names_in_the_source_quickstart_remain_bound_to_the_filter() -> Result<()> {
    let request =
        || z::ListDNSZones::request(NAME, SUB)?.with(z::ListDNSZones::PROJECT_ID, PROJECT);
    let entry = format!(
        r#"{{"domain":"{NAME}","subdomain":"dev","project_id":"{PROJECT}","status":"active","ns_default":["ns0.dom.scw.cloud","ns1.dom.scw.cloud"]}}"#
    );
    let _ = read(
        request()?,
        &format!("dns-zones?project_id={PROJECT}&domain={NAME}&dns_zone={SUB}"),
        &page("dns_zones", &entry),
    );
    delivery::rejected(
        &request()?,
        &DnsReview::default(),
        &page("dns_zones", &entry.replace("dev", "other")),
    )?;
    let duplicates = format!(
        r#"{{"dns_zones":[{entry},{}],"total_count":2}}"#,
        zone("dev")
    );
    delivery::rejected(&request()?, &DnsReview::default(), &duplicates)?;
    Ok(())
}
