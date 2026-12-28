use super::*;
use core::net::Ipv6Addr;

type Server<'a> = &'a ControlResponse<api::GetServer>;
type Vps<'a> = &'a ControlResponse<virtual_server::GetServer>;

/// One independently observed physical disk on the reviewed server. Provide
/// all disks from fresh inventory, not just the first page or an offer.
#[derive(Clone, Copy)]
pub struct DedicatedDisk<'a> {
    /// Parent used for the disk-list request, absent from its response.
    pub server_id: u64,
    /// Physical disk ID.
    pub id: u64,
    /// Exact connector reported by the server.
    pub connector: &'a str,
    /// Physical capacity in bytes.
    pub capacity: u64,
}

/// Product-specific evidence and acknowledgements for the exact typed record.
///
/// Use fresh observations. A review is not an idempotency key or a lock.
/// Confirm backups, recovery access, dependencies, entitlement and pricing
/// independently. Transport authority and the effect-specific C13 decision
/// are separate. A mutation never follows from a successful read alone.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum DedicatedChange<'a> {
    /// Place one new order after reconciling active and pending orders.
    Order {
        /// Remaining confirmed units (IP quantity for a failover order).
        remaining: u32,
        /// Matching pending or unresolved orders. Must be zero.
        outstanding: u32,
    },
    /// Order eligible options after checking all existing subscriptions.
    Subscribe {
        /// Current server observation.
        server: Server<'a>,
        /// Remaining number of eligible subscriptions.
        remaining: u32,
        /// Matching pending or unresolved orders. Must be zero.
        outstanding: u32,
    },
    /// Poll the existing service via the source's sensitive PATCH.
    ServiceStatus,
    /// Permanently terminate the exact service, SAN, IP, IPv6 block or RPN
    /// group after reconciling dependencies and any charges.
    Terminate,
    /// Permanently release a physical server and its data.
    Release(Server<'a>),
    /// Transition power on a physical server, including possible outage.
    Power(Server<'a>),
    /// Change hostname or IPv6 connectivity. Confirm the exact IPv6 choice.
    Configure(Server<'a>, Option<bool>),
    /// Replace all server tags, including an explicit empty list.
    ReplaceTags(Server<'a>),
    /// Rotate backup access after an independent backup inventory read.
    BackupAccess {
        /// Current server observation.
        server: Server<'a>,
        /// Expected backup ID (not the server's ID).
        backup_id: u64,
        /// Enable autologin or disable the ACL.
        widen: bool,
    },
    /// Open management access to the exact reviewed IPv4 source.
    OpenBmc {
        /// Server with a BMC.
        server: Server<'a>,
        /// Observed time since the last completed installation (at least one hour).
        since_install: core::time::Duration,
    },
    /// Revoke management access with an independent recovery route.
    CloseBmc(Server<'a>),
    /// Interrupt service and boot the observed rescue OS.
    Rescue(Server<'a>, &'a ControlResponse<api::GetOS>),
    /// Exit rescue after reviewing the normal boot target.
    ExitRescue(Server<'a>),
    /// Reinstall, erasing local data and changing administrator access.
    Install {
        /// Current server observation.
        server: Server<'a>,
        /// Compatible OS retrieved specifically for this server.
        os: &'a ControlResponse<api::GetOS>,
        /// Independently reviewed complete physical inventory.
        disks: &'a [DedicatedDisk<'a>],
    },
    /// Abort a running installation. A partial disk image may remain.
    CancelInstall(Server<'a>),
    /// Destroy and rebuild the reviewed physical arrays.
    RebuildRaid(Server<'a>, &'a [DedicatedDisk<'a>]),
    /// Attach independently confirmed available IPs to this server.
    Attach(Server<'a>),
    /// Detach these IPs after checking all existing routes.
    Detach,
    /// Change the virtual MAC association, accepting loss of connectivity.
    Mac,
    /// Publish this reverse DNS name.
    Reverse,
    /// Replace all IPv6 nameservers, including removal.
    Delegate,
    /// Create an available subnet in the independently verified parent.
    Subnet {
        /// ID of the observed parent.
        id: u64,
        /// Network address of the observed parent.
        network: Ipv6Addr,
        /// Prefix length of that parent.
        prefix: u8,
        /// Remaining reviewed quota for the requested child prefix.
        remaining: u64,
    },
    /// Allow eligible IPs from a fresh availability list for this SAN.
    GrantSan(
        &'a ControlResponse<san::GetRpnSan>,
        &'a ControlResponse<san::ListAvailableIPs>,
    ),
    /// Revoke existing SAN access, possibly interrupting active storage.
    RevokeSan(
        &'a ControlResponse<san::GetRpnSan>,
        &'a ControlResponse<san::ListIPs>,
    ),
    /// Connect reviewed, generation-compatible members.
    Connect,
    /// Remove members or leave, accepting connectivity loss.
    Disconnect,
    /// Invite the exact external servers to the private group.
    InviteExternal,
    /// Accept an invitation from the specified group on a fresh page.
    AcceptInvite(&'a ControlResponse<v1::ListRpnInvites>, u64),
    /// Reject an invitation from the specified group on a fresh page.
    RejectInvite(&'a ControlResponse<v1::ListRpnInvites>, u64),
    /// Rename an existing RPN group.
    RenameGroup,
    /// Change the VLAN for active members from a fresh page for this group.
    Vlan(
        &'a ControlResponse<v2::GetRpnV2Group>,
        &'a ControlResponse<v2::ListRpnV2Members>,
    ),
    /// Bridge these independently verified active v2 and v1 groups.
    Bridge(
        &'a ControlResponse<v2::GetRpnV2Group>,
        &'a ControlResponse<v1::GetRpnGroup>,
    ),
    /// Disable generation bridging for a currently compatible group.
    Unbridge(&'a ControlResponse<v2::GetRpnV2Group>),
    /// Release a VPS, losing its storage and accepting termination costs.
    ReleaseVps(Vps<'a>),
    /// Rename the VPS.
    RenameVps(Vps<'a>),
    /// Replace the root password after checking alternate recovery access.
    ResetVpsPassword(Vps<'a>),
    /// Start, stop or reboot according to the reviewed VPS request.
    PowerVps(Vps<'a>),
    /// Erase VPS storage and install the selected OS.
    ReinstallVps(Vps<'a>),
}

pub(super) fn family(spec: &Spec) -> Result<Access> {
    if spec.owner != 40
        || spec.risk == Risk::Read
        || spec.method == Method::Get
        || !spec.precondition
    {
        return Err(ContractError::Route);
    }
    match spec.key.rsplit_once('/').map(|(namespace, _)| namespace) {
        Some("dedibox/v1/Api") => Ok(Access::Phoenix),
        Some("dedibox/v1/IPv6BlockApi") => Ok(Access::Ipv6),
        Some("dedibox/v1/RpnSanApi") => Ok(Access::San),
        Some("dedibox/v1/RpnV1Api") => Ok(Access::RpnV1),
        Some("dedibox/v1/RpnV2Api") => Ok(Access::RpnV2),
        Some("vps/v1/VpsApi") => Ok(Access::Vps),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let access = family(spec)?;
    access::check(s, spec, intent, access)?;
    let Approval::Dedicated(approved) = intent.approval else {
        return Err(ContractError::Intent);
    };
    let change = approved.change.ok_or(ContractError::Intent)?;
    for item in s
        .fields
        .iter()
        .filter(|v| v.field.location == Location::Body)
    {
        let field = item.field.name;
        match &item.part {
            Part::Unsigned(0) if field.ends_with("_id") => return Err(ContractError::Value),
            Part::Null => return Err(ContractError::Value),
            Part::Text(value) if field.ends_with("password") => password(value)?,
            Part::Text(value) if field.ends_with("_id") => opaque(value)?,
            Part::Text(value) if field == "hostname" || field == "reverse" => dns(value)?,
            Part::Text(value) => label(value)?,
            Part::Array(values) if field.ends_with("_ids") || field == "servers" => {
                if field == "ssh_key_ids" {
                    texts(values, 128, opaque)?;
                } else {
                    ids(values)?;
                }
            }
            _ => {}
        }
    }
    match access {
        Access::Phoenix => phoenix::request(s, spec.key, change),
        Access::Vps => vps_change::request(s, spec.key, change),
        Access::Ipv6 | Access::San | Access::RpnV1 | Access::RpnV2 => {
            fabric::request(s, spec.key, change)
        }
        _ => Err(ContractError::Route),
    }
}

pub(super) fn order(change: Change<'_>, count: u32) -> Result<()> {
    match change {
        Change::Order {
            remaining,
            outstanding: 0,
        } if count > 0 && count <= remaining => Ok(()),
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn number(s: Subject<'_>, name: &str) -> Result<u64> {
    u64::try_from(s.get(name).ok_or(ContractError::Missing)?.integer()?)
        .map_err(|_| ContractError::Value)
}

pub(super) fn text<'a>(s: Subject<'a>, name: &str) -> Result<&'a str> {
    s.get(name).ok_or(ContractError::Missing)?.text()
}

pub(super) fn values<'a>(s: Subject<'a>, field: &str) -> Result<&'a [Part<'a>]> {
    let Some(Part::Array(items)) = s.get(field) else {
        return Err(ContractError::Missing);
    };
    Ok(items)
}

pub(super) fn nonempty<'a>(s: Subject<'a>, field: &str) -> Result<&'a [Part<'a>]> {
    let items = values(s, field)?;
    if items.is_empty() {
        return Err(ContractError::Missing);
    }
    Ok(items)
}

pub(super) fn ids(items: &[Part<'_>]) -> Result<()> {
    limit(items, 128)?;
    for (i, item) in items.iter().enumerate() {
        let n = item.integer()?;
        if n <= 0 {
            return Err(ContractError::Value);
        }
        if items.iter().take(i).any(|p| p.integer() == Ok(n)) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

pub(super) fn texts(items: &[Part<'_>], max: usize, check: fn(&str) -> Result<()>) -> Result<()> {
    limit(items, max)?;
    for (i, item) in items.iter().enumerate() {
        let value = item.text()?;
        check(value)?;
        if items.iter().take(i).any(|p| p.text() == Ok(value)) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

pub(super) fn dns(name: &str) -> Result<()> {
    let name = name.strip_suffix('.').unwrap_or(name);
    if name.len() > 253
        || name.parse::<IpAddr>().is_ok()
        || name.split('.').any(|p| {
            p.is_empty()
                || p.len() > 63
                || p.starts_with('-')
                || p.ends_with('-')
                || !p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn password(value: &str) -> Result<()> {
    if value.len() > 1024 || value.trim().is_empty() || value.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn account(s: Subject<'_>, org: Observed<'_>, project: Observed<'_>) -> Result<()> {
    let owner = s.account().organization().ok_or(ContractError::Scope)?;
    let target = s.account().project().ok_or(ContractError::Scope)?;
    if !org.inspect(|v| v == owner.as_str())? || !project.inspect(|v| v == target.as_str())? {
        return Err(ContractError::Scope);
    }
    Ok(())
}
