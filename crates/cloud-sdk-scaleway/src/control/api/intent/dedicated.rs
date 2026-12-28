//! Reviewed Dedibox Phoenix and experimental linked-account and VPS contracts.

use super::*;
use crate::identity::Zone;
use crate::wire::json::Kind as Json;
use core::net::IpAddr;
use dedibox::v1::{
    api, billing, i_pv6_block as ipv6, rpn, rpn_san as san, rpn_v1 as v1, rpn_v2 as v2,
};
use vps::v1::vps as virtual_server;

mod access;
mod change;
mod disks;
mod fabric;
mod hardware;
mod inventory;
mod linked;
mod network;
mod phoenix;
mod receipts;
mod virtual_servers;
mod vps_change;

use DedicatedAccess as Access;
use DedicatedChange as Change;
pub use access::{DedicatedAccess, DedicatedReview};
pub use change::{DedicatedChange, DedicatedDisk};

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    if spec.owner == 40 {
        return change::request(s, spec, intent);
    }
    let access = read_access(spec)?;
    access::check(s, spec, intent, access)?;
    filters(s, spec.key)
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    if spec.owner == 40 {
        return receipts::response(s, spec, data);
    }
    match read_access(spec)? {
        Access::Phoenix => inventory::read(s, spec.key, data),
        Access::Billing | Access::Ipv6 => linked::read(s, spec.key, data),
        Access::Rpn | Access::San | Access::RpnV1 | Access::RpnV2 => {
            network::read(s, spec.key, data)
        }
        Access::Vps => virtual_servers::read(s, spec.key, data),
    }
}

fn read_access(spec: &Spec) -> Result<Access> {
    if spec.owner != 39 || spec.method != Method::Get {
        return Err(ContractError::Route);
    }
    let family = match spec.key {
        api::ListFailoverIPs::ID
        | api::GetFailoverIP::ID
        | api::ListOffers::ID
        | api::GetOffer::ID
        | api::GetOrderedService::ID
        | api::ListOS::ID
        | api::GetOS::ID
        | api::GetRemainingQuota::ID
        | api::ListServers::ID
        | api::GetServer::ID
        | api::GetServerBackup::ID
        | api::GetBMCAccess::ID
        | api::ListServerDisks::ID
        | api::ListServerEvents::ID
        | api::GetServerInstall::ID
        | api::GetServerDefaultPartitioning::ID
        | api::GetRaid::ID
        | api::GetRescue::ID
        | api::ListSubscribableServerOptions::ID
        | api::ListServices::ID => Access::Phoenix,
        billing::CanOrder::ID
        | billing::GetInvoice::ID
        | billing::GetRefund::ID
        | billing::DownloadInvoice::ID
        | billing::DownloadRefund::ID
        | billing::ListInvoices::ID
        | billing::ListRefunds::ID => Access::Billing,
        ipv6::GetIPv6Block::ID
        | ipv6::GetIPv6BlockQuotas::ID
        | ipv6::ListIPv6Blocks::ID
        | ipv6::ListIPv6BlockSubnetsAvailable::ID => Access::Ipv6,
        rpn::GetRpnStatus::ID | rpn::ListRpnServerCapabilities::ID => Access::Rpn,
        san::ListRpnSans::ID
        | san::GetRpnSan::ID
        | san::ListAvailableIPs::ID
        | san::ListIPs::ID => Access::San,
        v1::GetRpnGroup::ID
        | v1::ListRpnCapableSanServers::ID
        | v1::ListRpnCapableServers::ID
        | v1::ListRpnGroups::ID
        | v1::ListRpnGroupMembers::ID
        | v1::ListRpnInvites::ID => Access::RpnV1,
        v2::GetRpnV2Group::ID
        | v2::ListRpnV2GroupLogs::ID
        | v2::ListRpnV2Groups::ID
        | v2::ListRpnV2CapableResources::ID
        | v2::ListRpnV2Members::ID => Access::RpnV2,
        virtual_server::GetOffer::ID
        | virtual_server::ListOffers::ID
        | virtual_server::ListLocations::ID
        | virtual_server::ListOS::ID
        | virtual_server::ListServers::ID
        | virtual_server::GetServer::ID => Access::Vps,
        _ => return Err(ContractError::Route),
    };
    Ok(family)
}

fn filters(s: Subject<'_>, key: &str) -> Result<()> {
    // Don't let an absent filter widen a scoped call to all linked projects.
    match key {
        api::ListFailoverIPs::ID
        | api::ListOffers::ID
        | api::GetOffer::ID
        | api::ListOS::ID
        | api::GetOS::ID
        | api::GetRemainingQuota::ID
        | api::ListServers::ID
        | api::ListServices::ID
        | billing::ListInvoices::ID
        | billing::ListRefunds::ID
        | billing::CanOrder::ID
        | ipv6::GetIPv6Block::ID
        | ipv6::GetIPv6BlockQuotas::ID
        | ipv6::ListIPv6Blocks::ID
        | rpn::GetRpnStatus::ID
        | rpn::ListRpnServerCapabilities::ID
        | san::ListRpnSans::ID
        | v1::ListRpnCapableServers::ID
        | v1::ListRpnCapableSanServers::ID
        | v1::ListRpnGroupMembers::ID
        | v1::ListRpnGroups::ID
        | v1::ListRpnInvites::ID
        | v2::ListRpnV2Groups::ID
        | v2::ListRpnV2CapableResources::ID => {
            s.query("project_id").ok_or(ContractError::Scope)?;
        }
        virtual_server::ListServers::ID
            if s.account().project().is_some() != s.query("project_id").is_some() =>
        {
            return Err(ContractError::Scope);
        }
        _ => {}
    }
    if key == api::ListOS::ID && s.query("server_id").is_none() && s.query("offer_id").is_none()
        || key == rpn::GetRpnStatus::ID
            && s.query("rpnv1_group_id").is_some()
            && s.query("rpnv2_group_id").is_some()
    {
        return Err(ContractError::Combination);
    }
    if let Some(Part::Array(sites)) = s.query("sold_in") {
        limit(sites, 64)?;
        if sites.is_empty() {
            return Err(ContractError::Missing);
        }
        for site in sites {
            label(site.text()?)?;
        }
    }
    Ok(())
}

fn label(v: &str) -> Result<()> {
    if v.trim().is_empty() || v.contains(char::is_control) || v.len() > 1024 {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn opaque(v: &str) -> Result<()> {
    label(v)?;
    if v.len() > 255
        || matches!(v, "." | "..")
        || v.contains(['/', '\\', '%', '?', '#'])
        || v.contains(char::is_whitespace)
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn needed(item: &Value, name: &str) -> Result<()> {
    item.required(name)?.with_text(label)?
}

fn optional<'a>(item: &'a Value, name: &str) -> Result<Option<&'a Value>> {
    Ok(item.get(name)?.filter(|v| v.kind() != Json::Null))
}

fn positive(v: &Value) -> Result<u64> {
    let id = validation::unsigned(v)?;
    if id == 0 {
        return Err(ContractError::Value);
    }
    Ok(id)
}

fn id(item: &Value) -> Result<u64> {
    positive(item.required("id")?)
}

fn bind(s: Subject<'_>, item: &Value, field: &str, path: &str) -> Result<()> {
    echo(
        item.required(field)?,
        s.path(path).ok_or(ContractError::Missing)?,
    )
}

fn owned(s: Subject<'_>, item: &Value) -> Result<()> {
    check_account(s.account(), item)?;
    item.required("organization_id")?;
    item.required("project_id")?;
    Ok(())
}

fn limit<T>(items: &[T], max: usize) -> Result<()> {
    if items.len() > max {
        return Err(ContractError::Limit);
    }
    Ok(())
}

fn array<'a>(v: &'a Value, name: &str, max: usize) -> Result<&'a [Value]> {
    let items = v.required(name)?.array()?;
    limit(items, max)?;
    Ok(items)
}

fn children<'a>(v: &'a Value, name: &str, max: usize) -> Result<&'a [Value]> {
    if optional(v, name)?.is_some() {
        return array(v, name, max);
    }
    Ok(&[])
}

fn unique(items: &[Value], key: &str) -> Result<()> {
    // Keep comparisons bounded on compact numeric lists; no allocation on untrusted counts.
    limit(items, 256)?;
    for (i, item) in items.iter().enumerate() {
        let n = positive(item.required(key)?)?;
        for prior in items.iter().take(i) {
            if validation::unsigned(prior.required(key)?)? == n {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

fn page<'a>(v: &'a Value, name: &str) -> Result<&'a [Value]> {
    let items = array(v, name, 100)?;
    unique(items, "id")?;
    Ok(items)
}

fn complete<'a>(v: &'a Value, name: &str) -> Result<&'a [Value]> {
    let list = array(v, name, 1024)?;
    if usize::try_from(validation::unsigned(v.required("total_count")?)?) != Ok(list.len()) {
        return Err(ContractError::Value);
    }
    Ok(list)
}

fn ip(v: &Value) -> Result<IpAddr> {
    v.with_text(|t| t.parse().map_err(|_| ContractError::Value))?
}
