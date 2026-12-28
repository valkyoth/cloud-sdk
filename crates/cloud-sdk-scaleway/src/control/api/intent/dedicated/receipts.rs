use super::api::*;
use super::change::{number, values};
use super::*;

// Empty successes are checked by the shared decoder, never via an invented
// object. A service ID is a provisioning receipt, not a finished server.
pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    match change::family(spec)? {
        Access::Phoenix => phoenix(s, spec.key, data),
        Access::Vps => vps_change::response(s, spec.key, data),
        Access::San if spec.key == san::CreateRpnSan::ID => service(s, data, "offer_id"),
        Access::Ipv6 => block(s, spec.key, data),
        Access::RpnV1 | Access::RpnV2 => group(s, spec.key, data),
        _ => Err(ContractError::Route),
    }
}

fn phoenix(s: Subject<'_>, key: &str, data: &Value) -> Result<()> {
    match key {
        GetService::ID | DeleteService::ID => {
            bind(s, data, "id", "service_id")?;
            inventory::service(data)?;
        }
        CreateServer::ID => service(s, data, "offer_id")?,
        SubscribeServerOption::ID => service(s, data, "option_id")?,
        CreateFailoverIPs::ID => {
            let services = complete(data, "services")?;
            if usize::try_from(number(s, "quantity")?) != Ok(services.len()) {
                return Err(ContractError::Combination);
            }
            unique(services, "id")?;
            for item in services {
                service(s, item, "offer_id")?;
            }
        }
        SubscribeStorageOptions::ID => {
            let services = array(data, "services", 128)?;
            unique(services, "id")?;
            let options = values(s, "options_ids")?;
            if services.len() != options.len() {
                return Err(ContractError::Combination);
            }
            for (i, item) in services.iter().enumerate() {
                inventory::service(item)?;
                if let Some(offer) = optional(item, "offer")? {
                    let product = id(offer)?;
                    if !options
                        .iter()
                        .any(|v| v.integer() == Ok(i128::from(product)))
                    {
                        return Err(ContractError::Scope);
                    }
                    for prior in services.iter().take(i) {
                        if optional(prior, "offer")?.map(id).transpose()? == Some(product) {
                            return Err(ContractError::Duplicate);
                        }
                    }
                }
            }
        }
        AttachFailoverIPToMacAddress::ID
        | DetachFailoverIPFromMacAddress::ID
        | UpdateReverse::ID => {
            bind(s, data, "ip_id", "ip_id")?;
            inventory::address(data, "version")?;
            if key == UpdateReverse::ID {
                reflect(s, data, "reverse")?;
            }
        }
        UpdateServer::ID | UpdateServerTags::ID => {
            bind(s, data, "id", "server_id")?;
            inventory::server(s, data)?;
            if s.get("hostname").is_some() {
                reflect(s, data, "hostname")?;
            }
            if key == UpdateServerTags::ID {
                selection(s, data, "tags")?;
            }
        }
        UpdateServerBackup::ID => backup(s, data)?,
        InstallServer::ID => {
            inventory::install(data)?;
            reflect(s, data, "os_id")?;
            reflect(s, data, "hostname")?;
            for name in ["root_password", "panel_password", "user_password"] {
                if data.get(name)?.is_some() {
                    return Err(ContractError::Value);
                }
            }
        }
        StartRescue::ID => {
            inventory::rescue(data)?;
            reflect(s, data, "os_id")?;
        }
        _ => return Err(ContractError::Route),
    }
    Ok(())
}

fn service(s: Subject<'_>, item: &Value, key: &str) -> Result<()> {
    inventory::service(item)?;
    if let Some(product) = optional(item, "offer")?
        && id(product)? != number(s, key)?
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn backup(s: Subject<'_>, data: &Value) -> Result<()> {
    let Approval::Dedicated(review) = s.intent.approval else {
        return Err(ContractError::Intent);
    };
    let Some(Change::BackupAccess { backup_id, .. }) = review.change else {
        return Err(ContractError::Intent);
    };
    inventory::backup(data)?;
    if id(data)? != backup_id || data.get("password")?.is_some() {
        return Err(ContractError::Scope);
    }
    for name in ["acl_enabled", "autologin"] {
        if let Some(Part::Bool(expected)) = s.get(name)
            && data.required(name)?.boolean()? != *expected
        {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

fn group(s: Subject<'_>, key: &str, data: &Value) -> Result<()> {
    match key {
        v1::CreateRpnGroup::ID => reflect(s, data, "name")?,
        v2::CreateRpnV2Group::ID => {
            reflect(s, data, "name")?;
            reflect(s, data, "type")?;
        }
        v1::UpdateRpnGroupName::ID | v2::UpdateRpnV2GroupName::ID => {
            bind(s, data, "id", "group_id")?;
            reflect(s, data, "name")?;
        }
        v1::AddRpnGroupMembers::ID | v1::DeleteRpnGroupMembers::ID => {
            bind(s, data, "id", "group_id")?
        }
        _ => return Err(ContractError::Route),
    }
    network::group(
        s,
        data,
        matches!(key, v2::CreateRpnV2Group::ID | v2::UpdateRpnV2GroupName::ID),
    )
}

fn block(s: Subject<'_>, key: &str, data: &Value) -> Result<()> {
    linked::block(data, None)?;
    match key {
        ipv6::CreateIPv6Block::ID => {
            if linked::network(data)?.1 != 48 {
                return Err(ContractError::Scope);
            }
        }
        ipv6::CreateIPv6BlockSubnet::ID => {
            if linked::network(data)? != fabric::subnet(s)? || id(data)? == number(s, "block_id")? {
                return Err(ContractError::Scope);
            }
        }
        ipv6::UpdateIPv6Block::ID => {
            bind(s, data, "id", "block_id")?;
            selection(s, data, "nameservers")?;
        }
        _ => return Err(ContractError::Route),
    }
    Ok(())
}

fn reflect(s: Subject<'_>, data: &Value, key: &str) -> Result<()> {
    echo(
        data.required(key)?,
        s.get(key).ok_or(ContractError::Missing)?,
    )
}

fn selection(s: Subject<'_>, data: &Value, key: &str) -> Result<()> {
    let want = values(s, key)?;
    let got = array(data, key, 128)?;
    if got.len() != want.len() {
        return Err(ContractError::Scope);
    }
    for value in want {
        let name = value.text()?;
        if !got.iter().any(|v| {
            v.with_text(|x| {
                if key == "nameservers" {
                    fabric::same_dns(x, name)
                } else {
                    x == name
                }
            })
            .unwrap_or(false)
        }) {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}
