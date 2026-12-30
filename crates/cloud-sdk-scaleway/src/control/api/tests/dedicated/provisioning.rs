use super::api::*;
use super::*;

#[test]
fn order_status_subscription_and_termination_are_different_decisions() -> Result<()> {
    let path = format!("{BASE}/servers/42");
    let server = current("ready")?;
    let subscribe = Change::Subscribe {
        server: &server,
        remaining: 2,
        outstanding: 0,
    };
    change!(
        Phoenix,
        CreateServer::request(11, &[55], PROJECT)?.with(CreateServer::DATACENTER_NAME, "DC3")?,
        ORDER,
        Post,
        &format!("{BASE}/servers"),
        Some(&format!(
            r#"{{"offer_id":11,"server_option_ids":[55],"project_id":"{PROJECT}","datacenter_name":"DC3"}}"#
        )),
        SERVICE,
    );
    change!(
        Phoenix,
        GetService::request(91)?,
        Change::ServiceStatus,
        Patch,
        &format!("{BASE}/services/91"),
        Some("{}"),
        SERVICE,
    );
    change!(
        Phoenix,
        SubscribeServerOption::request(42, 53)?,
        subscribe,
        Patch,
        &format!("{path}/subscribe-server-option"),
        Some(r#"{"option_id":53}"#),
        SERVICE,
    );
    change!(
        Phoenix,
        SubscribeStorageOptions::request(42, &[57])?,
        subscribe,
        Post,
        &format!("{path}/subscribe-storage-options"),
        Some(r#"{"options_ids":[57]}"#),
        &format!(r#"{{"services":[{SERVICE}]}}"#),
    );
    change!(
        Phoenix,
        DeleteService::request(91)?,
        Change::Terminate,
        Delete,
        &format!("{BASE}/services/91"),
        None,
        SERVICE,
    );
    change!(
        Phoenix,
        DeleteServer::request(42)?,
        Change::Release(&server),
        Delete,
        &path,
        None,
        ""
    );
    Ok(())
}

#[test]
fn editing_access_and_replacing_tags_are_separate_from_administration() -> Result<()> {
    let server = current("ready")?;
    let path = format!("{BASE}/servers/42");
    change!(
        Phoenix,
        UpdateServer::request(42)?
            .with(UpdateServer::ENABLE_IPV6, false)?
            .with(UpdateServer::HOSTNAME, "box.example")?,
        Change::Configure(&server, Some(false)),
        Patch,
        &path,
        Some(r#"{"hostname":"box.example","enable_ipv6":false}"#),
        &owned_item(
            42,
            r#""hostname":"box.example","status":"ready","zone":"fr-par-1","ipv6_slaac":false"#
        ),
    );
    with_password(|password| {
        change!(
            Phoenix,
            UpdateServerBackup::request(42)?
                .with(UpdateServerBackup::PASSWORD, password)?
                .with(UpdateServerBackup::AUTOLOGIN, false)?
                .with(UpdateServerBackup::ACL_ENABLED, true)?,
            Change::BackupAccess {
                server: &server,
                backup_id: 9,
                widen: false
            },
            Patch,
            &format!("{path}/backups"),
            Some(&format!(
                r#"{{"password":"{password}","autologin":false,"acl_enabled":true}}"#
            )),
            r#"{"id":9,"status":"ready","autologin":false,"acl_enabled":true}"#,
        );
        Ok(())
    })?;
    change!(
        Phoenix,
        UpdateServerTags::request(42, &[])?,
        Change::ReplaceTags(&server),
        Post,
        &format!("{path}/tags"),
        Some(r#"{"tags":[]}"#),
        &owned_item(42, r#""status":"ready","zone":"fr-par-1","tags":[]"#),
    );
    Ok(())
}

#[test]
fn failover_orders_routes_mac_and_reverse() -> Result<()> {
    let server = current("ready")?;
    let path = format!("{BASE}/failover-ips");
    let addr = r#"{"ip_id":17,"address":"192.0.2.1","version":"ipv4","reverse":"box.example"}"#;
    change!(
        Phoenix,
        CreateFailoverIPs::request(11, PROJECT, 1)?,
        ORDER,
        Post,
        &path,
        Some(&format!(
            r#"{{"offer_id":11,"project_id":"{PROJECT}","quantity":1}}"#
        )),
        &list("services", SERVICE),
    );
    change!(
        Phoenix,
        AttachFailoverIPs::request(42, &[17, 18])?,
        Change::Attach(&server),
        Post,
        &format!("{path}/attach"),
        Some(r#"{"server_id":42,"fips_ids":[17,18]}"#),
        "",
    );
    change!(
        Phoenix,
        AttachFailoverIPToMacAddress::request(17, "kvm")?
            .with(AttachFailoverIPToMacAddress::MAC, "02:00:00:00:00:01")?,
        Change::Mac,
        Post,
        &format!("{path}/17/attach-to-mac-address"),
        Some(r#"{"type":"kvm","mac":"02:00:00:00:00:01"}"#),
        addr,
    );
    change!(
        Phoenix,
        UpdateReverse::request(17, "box.example")?,
        Change::Reverse,
        Patch,
        &format!("{BASE}/reverses/17"),
        Some(r#"{"reverse":"box.example"}"#),
        addr,
    );
    change!(
        Phoenix,
        DetachFailoverIPFromMacAddress::request(17)?,
        Change::Mac,
        Post,
        &format!("{path}/17/detach-from-mac-address"),
        Some("{}"),
        addr,
    );
    change!(
        Phoenix,
        DetachFailoverIPs::request(&[17, 18])?,
        Change::Detach,
        Post,
        &format!("{path}/detach"),
        Some(r#"{"fips_ids":[17,18]}"#),
        "",
    );
    change!(
        Phoenix,
        DeleteFailoverIP::request(17)?,
        Change::Terminate,
        Delete,
        &format!("{path}/17"),
        None,
        "",
    );
    Ok(())
}
