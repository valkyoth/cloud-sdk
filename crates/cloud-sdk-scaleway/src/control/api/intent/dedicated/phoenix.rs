use super::api::*;
use super::change::{nonempty, number, text, values};
use super::*;
use core::net::Ipv4Addr;

const STABLE: &[&str] = &["ready", "stopped"];

pub(super) fn request(s: Subject<'_>, key: &str, change: Change<'_>) -> Result<()> {
    match (key, change) {
        (CreateServer::ID, approval) => {
            change::order(approval, 1)?;
            let product = number(s, "offer_id")?;
            for option in values(s, "server_option_ids")? {
                if option.integer()? == i128::from(product) {
                    return Err(ContractError::Combination);
                }
            }
        }
        (CreateFailoverIPs::ID, approval) => {
            let count = u32::try_from(number(s, "quantity")?).map_err(|_| ContractError::Value)?;
            if !(1..=128).contains(&count) {
                return Err(ContractError::Limit);
            }
            change::order(approval, count)?;
        }
        (
            SubscribeServerOption::ID | SubscribeStorageOptions::ID,
            Change::Subscribe {
                server: observed,
                remaining,
                outstanding,
            },
        ) => {
            server(s, observed, STABLE)?;
            let count = if key == SubscribeStorageOptions::ID {
                u32::try_from(nonempty(s, "options_ids")?.len())
                    .map_err(|_| ContractError::Limit)?
            } else {
                1
            };
            change::order(
                Change::Order {
                    remaining,
                    outstanding,
                },
                count,
            )?;
            if let Presence::Value(options) = observed.data()?.get(Server::OPTIONS)? {
                for option in options.iter() {
                    let offer = option?.get(ServerOption::OFFER)?.required()?;
                    let product = offer.get(Offer::ID)?.required()?;
                    if key == SubscribeServerOption::ID && number(s, "option_id")? == product
                        || key == SubscribeStorageOptions::ID
                            && values(s, "options_ids")?
                                .iter()
                                .any(|v| v.integer() == Ok(i128::from(product)))
                    {
                        return Err(ContractError::Intent);
                    }
                }
            }
        }
        (GetService::ID, Change::ServiceStatus)
        | (DeleteService::ID | DeleteFailoverIP::ID, Change::Terminate)
        | (DetachFailoverIPFromMacAddress::ID, Change::Mac)
        | (UpdateReverse::ID, Change::Reverse) => {}
        (AttachFailoverIPToMacAddress::ID, Change::Mac) => {
            if text(s, "type")? == "mac_type_unknown" {
                return Err(ContractError::Value);
            }
            if let Some(value) = s.get("mac") {
                mac(value.text()?)?;
            }
        }
        (AttachFailoverIPs::ID, Change::Attach(observed)) => {
            nonempty(s, "fips_ids")?;
            server(s, observed, STABLE)?;
        }
        (DetachFailoverIPs::ID, Change::Detach) => {
            nonempty(s, "fips_ids")?;
        }
        (DeleteServer::ID, Change::Release(observed)) => server(s, observed, STABLE)?,
        (StartServer::ID, Change::Power(observed)) => server(s, observed, &["stopped"])?,
        (StopServer::ID | RebootServer::ID, Change::Power(observed)) => {
            server(s, observed, &["ready"])?
        }
        (CancelServerInstall::ID, Change::CancelInstall(observed)) => {
            server(s, observed, &["installing"])?
        }
        (StartRescue::ID, Change::Rescue(observed, os)) => {
            server(s, observed, STABLE)?;
            let os = os.data()?;
            if number(s, "os_id")? != os.get(OS::ID)?.required()?
                || !os.get(OS::TYPE_)?.required()?.inspect(|v| v == "rescue")?
            {
                return Err(ContractError::Intent);
            }
        }
        (StopRescue::ID, Change::ExitRescue(observed)) => server(s, observed, &["rescue"])?,
        (
            InstallServer::ID,
            Change::Install {
                server: observed,
                os,
                disks,
            },
        ) => {
            server(s, observed, STABLE)?;
            disks::installation(s, os, disks)?;
        }
        (UpdateRaid::ID, Change::RebuildRaid(observed, disks)) => {
            server(s, observed, STABLE)?;
            disks::raid(s, disks)?;
        }
        _ => return access(s, key, change),
    }
    Ok(())
}

fn access(s: Subject<'_>, key: &str, change: Change<'_>) -> Result<()> {
    match (key, change) {
        (
            StartBMCAccess::ID,
            Change::OpenBmc {
                server: observed, ..
            },
        )
        | (StopBMCAccess::ID, Change::CloseBmc(observed)) => {
            server(
                s,
                observed,
                &["ready", "stopped", "rescue", "error", "installing"],
            )?;
            if !observed.data()?.get(Server::HAS_BMC)?.required()? {
                return Err(ContractError::Intent);
            }
            if let Change::OpenBmc { since_install, .. } = change {
                if since_install.as_secs() < 3600 {
                    return Err(ContractError::Intent);
                }
                let ip: Ipv4Addr = text(s, "ip")?.parse().map_err(|_| ContractError::Value)?;
                if ip.is_unspecified()
                    || ip.is_broadcast()
                    || ip.is_multicast()
                    || ip.is_loopback()
                    || ip.is_link_local()
                {
                    return Err(ContractError::Value);
                }
            }
        }
        (UpdateServer::ID, Change::Configure(observed, ipv6)) => {
            server(s, observed, STABLE)?;
            let enabled = flag(s, "enable_ipv6")?;
            if s.get("hostname").is_none() && enabled.is_none() {
                return Err(ContractError::Missing);
            }
            if enabled != ipv6 {
                return Err(ContractError::Intent);
            }
        }
        (
            UpdateServerBackup::ID,
            Change::BackupAccess {
                server: observed,
                backup_id,
                widen,
            },
        ) => {
            server(s, observed, STABLE)?;
            let auto = flag(s, "autologin")?;
            let acl = flag(s, "acl_enabled")?;
            if auto.is_none() && acl.is_none() && s.get("password").is_none() {
                return Err(ContractError::Missing);
            }
            if backup_id == 0 || widen != (auto == Some(true) || acl == Some(false)) {
                return Err(ContractError::Intent);
            }
        }
        (UpdateServerTags::ID, Change::ReplaceTags(observed)) => {
            server(s, observed, STABLE)?;
            change::texts(values(s, "tags")?, 128, label)?;
        }
        _ => return Err(ContractError::Intent),
    }
    Ok(())
}

fn flag(s: Subject<'_>, name: &str) -> Result<Option<bool>> {
    match s.get(name) {
        Some(Part::Bool(v)) => Ok(Some(*v)),
        None => Ok(None),
        _ => Err(ContractError::Value),
    }
}

fn server(s: Subject<'_>, observed: &ControlResponse<GetServer>, states: &[&str]) -> Result<()> {
    let Locality::Zonal(zone) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    let item = observed.data()?;
    change::account(
        s,
        item.get(Server::ORGANIZATION_ID)?.required()?,
        item.get(Server::PROJECT_ID)?.required()?,
    )?;
    if item.get(Server::ID)?.required()? != number(s, "server_id")?
        || !item
            .get(Server::ZONE)?
            .required()?
            .inspect(|v| v == zone.as_str())?
    {
        return Err(ContractError::Scope);
    }
    if !item
        .get(Server::STATUS)?
        .required()?
        .inspect(|v| states.contains(&v))?
    {
        return Err(ContractError::Intent);
    }
    Ok(())
}

fn mac(value: &str) -> Result<()> {
    let mut parts = value.split(':');
    let mut bytes = [0u8; 6];
    for byte in &mut bytes {
        let pair = parts.next().ok_or(ContractError::Value)?;
        if pair.len() != 2 || !pair.bytes().all(|v| v.is_ascii_hexdigit()) {
            return Err(ContractError::Value);
        }
        *byte = u8::from_str_radix(pair, 16).map_err(|_| ContractError::Value)?;
    }
    let [first, ..] = bytes;
    if parts.next().is_some() || bytes == [0; 6] || first & 1 != 0 {
        return Err(ContractError::Value);
    }
    Ok(())
}
