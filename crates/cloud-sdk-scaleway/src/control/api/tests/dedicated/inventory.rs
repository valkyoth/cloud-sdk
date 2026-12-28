use super::api::*;
use super::*;

#[test]
fn phoenix_servers_disk_and_recovery_inventory() -> Result<()> {
    let path = format!("{BASE}/servers/42");
    let result = read!(
        Phoenix,
        ListServers::request()?
            .with(ListServers::PROJECT_ID, PROJECT)?
            .with(ListServers::PAGE_SIZE, 2)?
            .with(ListServers::SEARCH, "a &b")?,
        &format!("{BASE}/servers?page_size=2&project_id={PROJECT}&search=a%20%26b"),
        &list("servers", &server()),
    );
    assert_eq!(result.page().and_then(Page::total), Some(1));
    let detail = read!(Phoenix, GetServer::request(42)?, &path, &server());
    assert_eq!(detail.data()?.get(Server::ID)?.required()?, 42);
    let _ = read!(
        Phoenix,
        ListServerDisks::request(42)?.with(ListServerDisks::PAGE, 1)?,
        &format!("{path}/disks?page=1"),
        &list("disks", DISK),
    );
    let _ = read!(
        Phoenix,
        ListServerEvents::request(42)?,
        &format!("{path}/events"),
        &list(
            "events",
            r#"{"event_id":"8","date":"2025-11-01T10:00:00Z","description":"reboot"}"#
        ),
    );
    let _ = read!(
        Phoenix,
        GetServerBackup::request(42)?,
        &format!("{path}/backups"),
        r#"{"id":7,"status":"ready","quota_space":"5000","quota_space_used":"1"}"#,
    );
    let _ = read!(
        Phoenix,
        GetBMCAccess::request(42)?,
        &format!("{path}/bmc-access"),
        r#"{"status":"created","url":"https://console.example.invalid/","login":"fixture","password":"fixture","expires_at":"2027-01-01T00:00:00Z"}"#,
    );
    let _ = read!(
        Phoenix,
        GetRescue::request(42)?,
        &format!("{path}/rescue"),
        r#"{"os_id":"5","login":"fixture","password":"fixture","protocol":"ssh"}"#,
    );
    let _ = read!(
        Phoenix,
        GetServerInstall::request(42)?,
        &format!("{path}/install"),
        r#"{"status":"installing","os_id":3,"partitions":[{"file_system":"ext4","capacity":4096}]}"#,
    );
    let _ = read!(
        Phoenix,
        GetServerDefaultPartitioning::request(42, 3)?,
        &format!("{path}/partitioning/3"),
        r#"{"partitions":[{"file_system":"ext4","capacity":"4096","connectors":["SATA0"]}]}"#,
    );
    let _ = read!(
        Phoenix,
        GetRaid::request(42)?,
        &format!("{path}/raid"),
        &format!(r#"{{"raid_arrays":[{{"raid_level":"no_raid","disks":[{DISK}]}}]}}"#),
    );
    Ok(())
}

#[test]
fn phoenix_catalog_preserves_zone_project_and_distinct_product_id() -> Result<()> {
    let _ = read!(
        Phoenix,
        ListOffers::request()?
            .with(ListOffers::PROJECT_ID, PROJECT)?
            .with(ListOffers::SOLD_IN, &["DC2", "DC3"])?
            .with(ListOffers::AVAILABLE_ONLY, true)?,
        &format!("{BASE}/offers?project_id={PROJECT}&sold_in=DC2%2CDC3&available_only=true"),
        &list("offers", OFFER),
    );
    let _ = read!(
        Phoenix,
        GetOffer::request(11)?.with(GetOffer::PROJECT_ID, PROJECT)?,
        &format!("{BASE}/offers/11?project_id={PROJECT}"),
        r#"{"id":11,"name":"Example","offer_id":9001}"#,
    );
    let _ = read!(
        Phoenix,
        ListSubscribableServerOptions::request(42)?,
        &format!("{BASE}/servers/42/subscribable-server-options"),
        &list(
            "server_options",
            r#"{"id":44,"name":"Backup","backup_info":{"size":"5000"}}"#
        ),
    );
    let os = r#"{"id":"3","name":"Linux","type":"server"}"#;
    let _ = read!(
        Phoenix,
        ListOS::request()?
            .with(ListOS::TYPE_, "server")?
            .with(ListOS::PROJECT_ID, PROJECT)?
            .with(ListOS::OFFER_ID, 11)?,
        &format!("{BASE}/os?type=server&project_id={PROJECT}&offer_id=11"),
        &list("os", os),
    );
    let _ = read!(
        Phoenix,
        GetOS::request(3, 42)?.with(GetOS::PROJECT_ID, PROJECT)?,
        &format!("{BASE}/os/3?server_id=42&project_id={PROJECT}"),
        os,
    );
    let _ = read!(
        Phoenix,
        ListServices::request()?.with(ListServices::PROJECT_ID, PROJECT)?,
        &format!("{BASE}/services?project_id={PROJECT}"),
        &list("services", SERVICE),
    );
    let _ = read!(
        Phoenix,
        GetOrderedService::request(91)?,
        &format!("{BASE}/ordered-services/91"),
        SERVICE,
    );
    Ok(())
}

#[test]
fn failover_and_quotas_accept_uint64_without_rounding() -> Result<()> {
    let address = r#"{"id":"18446744073709551615","address":"192.0.2.1","cidr":32,"ip_version":"ipv4","server_id":null}"#;
    let _ = read!(
        Phoenix,
        ListFailoverIPs::request()?
            .with(ListFailoverIPs::PROJECT_ID, PROJECT)?
            .with(ListFailoverIPs::ONLY_AVAILABLE, true)?,
        &format!("{BASE}/failover-ips?project_id={PROJECT}&only_available=true"),
        &list("failover_ips", address),
    );
    let _ = read!(
        Phoenix,
        GetFailoverIP::request(u64::MAX)?,
        &format!("{BASE}/failover-ips/18446744073709551615"),
        address,
    );
    let _ = read!(
        Phoenix,
        GetRemainingQuota::request()?.with(GetRemainingQuota::PROJECT_ID, PROJECT)?,
        &format!("{BASE}/remaining-quota?project_id={PROJECT}"),
        r#"{"failover_ip_quota":4,"failover_ip_remaining_quota":3,"failover_block_quota":2,"failover_block_remaining_quota":0}"#,
    );
    Ok(())
}
