use super::virtual_server::*;
use super::*;

pub(super) fn request(s: Subject<'_>, key: &str, change: Change<'_>) -> Result<()> {
    let (observed, required) = match (key, change) {
        (CreateServer::ID, approval) => return change::order(approval, 1),
        (DeleteServer::ID, Change::ReleaseVps(v))
        | (ReinstallServer::ID, Change::ReinstallVps(v))
        | (ChangeServerHostname::ID, Change::RenameVps(v)) => (v, None),
        (ChangeServerPassword::ID, Change::ResetVpsPassword(v)) => (v, Some("active")),
        (ManageServerPower::ID, Change::PowerVps(v)) => {
            let state = match change::text(s, "action")? {
                "power_on" => "stopped",
                "power_off" | "reboot" => "active",
                _ => return Err(ContractError::Value),
            };
            (v, Some(state))
        }
        _ => return Err(ContractError::Intent),
    };
    let server = observed.data()?;
    change::account(
        s,
        server.get(Server::ORGANIZATION_ID)?.required()?,
        server.get(Server::PROJECT_ID)?.required()?,
    )?;
    let expected = change::text(s, "server_id")?;
    if !server
        .get(Server::ID)?
        .required()?
        .inspect(|id| id == expected)?
    {
        return Err(ContractError::Scope);
    }
    if !server.get(Server::STATUS)?.required()?.inspect(|status| {
        required.map_or(matches!(status, "active" | "stopped"), |v| v == status)
    })? {
        return Err(ContractError::Intent);
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, key: &str, item: &Value) -> Result<()> {
    virtual_servers::server(s, item)?;
    if key != CreateServer::ID {
        bind(s, item, "id", "server_id")?;
    }
    let fields: &[&str] = match key {
        CreateServer::ID => &["hostname", "offer_id", "location_id", "os_id"],
        ChangeServerHostname::ID => &["hostname"],
        ReinstallServer::ID => &["os_id"],
        DeleteServer::ID | ChangeServerPassword::ID | ManageServerPower::ID => &[],
        _ => return Err(ContractError::Route),
    };
    for name in fields {
        echo(
            item.required(name)?,
            s.get(name).ok_or(ContractError::Missing)?,
        )?;
    }
    if item.get("password")?.is_some() {
        return Err(ContractError::Value);
    }
    Ok(())
}
