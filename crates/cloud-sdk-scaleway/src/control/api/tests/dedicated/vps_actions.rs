use super::virtual_server::*;
use super::*;

#[test]
fn global_vps_orders_administration_and_deletion_return_server_objects() -> Result<()> {
    let observed = active_vps()?;
    let path = "/vps/v1/servers/vps-42";
    let server = format!(
        r#"{{"id":"vps-42","project_id":"{PROJECT}","organization_id":"{ORG}","status":"active","hostname":"v.example","location_id":"par","offer_id":"basic","os_id":"debian"}}"#
    );
    change!(
        Vps,
        CreateServer::request(PROJECT, "basic", "debian", "par", "v.example")?
            .with(CreateServer::SSH_KEY_ID, "key-1")?,
        ORDER,
        Post,
        "/vps/v1/servers",
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","offer_id":"basic","os_id":"debian","location_id":"par","hostname":"v.example","ssh_key_id":"key-1"}}"#
        )),
        &server,
    );
    change!(
        Vps,
        ChangeServerHostname::request("vps-42", "v.example")?,
        Change::RenameVps(&observed),
        Post,
        &format!("{path}/change-hostname"),
        Some(r#"{"hostname":"v.example"}"#),
        &server,
    );
    with_password(|password| {
        change!(
            Vps,
            ChangeServerPassword::request("vps-42", password)?,
            Change::ResetVpsPassword(&observed),
            Post,
            &format!("{path}/change-password"),
            Some(&format!(r#"{{"password":"{password}"}}"#)),
            &server,
        );
        Ok(())
    })?;
    change!(
        Vps,
        ManageServerPower::request("vps-42", "reboot")?,
        Change::PowerVps(&observed),
        Post,
        &format!("{path}/manage-power"),
        Some(r#"{"action":"reboot"}"#),
        &server,
    );
    change!(
        Vps,
        ReinstallServer::request("vps-42", "debian")?.with(ReinstallServer::SSH_KEY_ID, "key-1")?,
        Change::ReinstallVps(&observed),
        Post,
        &format!("{path}/reinstall"),
        Some(r#"{"os_id":"debian","ssh_key_id":"key-1"}"#),
        &server,
    );
    change!(
        Vps,
        DeleteServer::request("vps-42")?,
        Change::ReleaseVps(&observed),
        Delete,
        path,
        None,
        &server
    );
    Ok(())
}
