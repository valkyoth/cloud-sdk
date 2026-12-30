use super::api::*;
use super::*;

#[test]
fn management_and_rescue_require_current_state() -> Result<()> {
    let path = format!("{BASE}/servers/42");
    let ready = current("ready")?;
    let rescue = current("rescue")?;
    let os = system("rescue")?;
    change!(
        Phoenix,
        StartBMCAccess::request(42, "192.0.2.1")?,
        Change::OpenBmc {
            server: &ready,
            since_install: core::time::Duration::from_secs(3600)
        },
        Post,
        &format!("{path}/bmc-access"),
        Some(r#"{"ip":"192.0.2.1"}"#),
        "",
    );
    change!(
        Phoenix,
        StopBMCAccess::request(42)?,
        Change::CloseBmc(&ready),
        Delete,
        &format!("{path}/bmc-access"),
        None,
        "",
    );
    change!(
        Phoenix,
        StartRescue::request(42, 3)?,
        Change::Rescue(&ready, &os),
        Post,
        &format!("{path}/rescue"),
        Some(r#"{"os_id":3}"#),
        r#"{"os_id":"3","protocol":"ssh","login":"fixture","password":"fixture"}"#,
    );
    change!(
        Phoenix,
        StopRescue::request(42)?,
        Change::ExitRescue(&rescue),
        Delete,
        &format!("{path}/rescue"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn power_commands_send_objects_not_implicit_boot_options() -> Result<()> {
    let path = format!("{BASE}/servers/42");
    let ready = current("ready")?;
    let stopped = current("stopped")?;
    change!(
        Phoenix,
        StartServer::request(42)?,
        Change::Power(&stopped),
        Post,
        &format!("{path}/start"),
        Some("{}"),
        "",
    );
    change!(
        Phoenix,
        RebootServer::request(42)?,
        Change::Power(&ready),
        Post,
        &format!("{path}/reboot"),
        Some("{}"),
        "",
    );
    change!(
        Phoenix,
        StopServer::request(42)?,
        Change::Power(&ready),
        Post,
        &format!("{path}/stop"),
        Some("{}"),
        "",
    );
    Ok(())
}

#[test]
fn physical_raid_install_and_cancel_have_independent_reviews() -> Result<()> {
    let path = format!("{BASE}/servers/42");
    let ready = current("ready")?;
    let installing = current("installing")?;
    let os = system("server")?;
    let array =
        UpdatableRaidArray::object(&[81, 82])?.with(UpdatableRaidArray::RAID_LEVEL, "raid1")?;
    let arrays = [&array];
    change!(
        Phoenix,
        UpdateRaid::request(42, &arrays)?,
        Change::RebuildRaid(&ready, DISKS),
        Post,
        &format!("{path}/update-raid"),
        Some(r#"{"raid_arrays":[{"raid_level":"raid1","disk_ids":[81,82]}]}"#),
        "",
    );
    let root = InstallPartition::object()?
        .with(InstallPartition::FILE_SYSTEM, "ext4")?
        .with(InstallPartition::MOUNT_POINT, "/")?
        .with(InstallPartition::RAID_LEVEL, "raid1")?
        .with(InstallPartition::CAPACITY, 4096)?
        .with(InstallPartition::CONNECTORS, &["SATA0", "SATA1"])?;
    let parts = [&root];
    with_password(|password| {
        change!(
            Phoenix,
            InstallServer::request(42, 3, "box.example")?
                .with(InstallServer::ROOT_PASSWORD, password)?
                .with(InstallServer::PARTITIONS, &parts)?
                .with(InstallServer::SSH_KEY_IDS, &["key-3"])?,
            Change::Install {
                server: &ready,
                os: &os,
                disks: DISKS
            },
            Post,
            &format!("{path}/install"),
            Some(&format!(
                r#"{{"os_id":3,"hostname":"box.example","root_password":"{password}","partitions":[{{"file_system":"ext4","mount_point":"/","raid_level":"raid1","capacity":4096,"connectors":["SATA0","SATA1"]}}],"ssh_key_ids":["key-3"]}}"#
            )),
            r#"{"os_id":3,"hostname":"box.example","status":"booting"}"#,
        );
        Ok(())
    })?;
    change!(
        Phoenix,
        CancelServerInstall::request(42)?,
        Change::CancelInstall(&installing),
        Post,
        &format!("{path}/cancel-install"),
        None,
        "",
    );
    Ok(())
}
