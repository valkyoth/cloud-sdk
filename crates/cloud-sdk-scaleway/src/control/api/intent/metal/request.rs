use super::*;
use MetalChange as Change;
use MetalPower::{Ready, Stopped};

pub(super) fn check(s: Subject<'_>, action: &str, review: &MetalReview<'_>) -> Result<()> {
    if let Some(Part::Text(name)) = s.get("name") {
        label(name, 255)?;
    }
    match action {
        "GetOffer"
        | "GetOS"
        | "GetOption"
        | "GetDefaultPartitioningSchema"
        | "ListOffers"
        | "ListOptions"
        | "ListOS" => {
            if matches!(
                s.query("subscription_period"),
                Some(Part::Text("unknown_subscription_period"))
            ) {
                return Err(ContractError::Value);
            }
            return confirm(matches!(review.change, Change::Observe));
        }
        "CreateServer" | "BatchCreateServers" => {
            let Change::Order(order) = review.change else {
                return Err(ContractError::Intent);
            };
            return install::order(s, action == "BatchCreateServers", order);
        }
        "ListServers" => {
            inventory(s)?;
            description(s)?;
            strings(s, "status", 16, |v| match v {
                "delivering" | "ready" | "stopping" | "stopped" | "starting" | "error"
                | "deleting" | "locked" | "out_of_stock" | "ordered" | "resetting"
                | "migrating" => Ok(()),
                _ => Err(ContractError::Value),
            })?;
            return confirm(matches!(review.change, Change::Observe));
        }
        _ => {}
    }
    project(s)?;
    match action {
        "GetServer" | "GetBMCAccess" | "GetServerMetrics" | "ListServerEvents" => {
            confirm(matches!(review.change, Change::Observe))
        }
        "ListSettings" => {
            scoped(s)?;
            confirm(matches!(review.change, Change::Observe))
        }
        "UpdateSetting" => confirm(matches!((review.change,s.get("enabled")),
            (Change::Setting(expected),Some(Part::Bool(actual))) if expected==*actual)),
        "ValidatePartitioningSchema" => {
            let Change::ValidateLayout {
                offer_id,
                os_id,
                disks,
            } = review.change
            else {
                return Err(ContractError::Intent);
            };
            confirm(required(s, "offer_id")? == offer_id && required(s, "os_id")? == os_id)?;
            layout::request(s, disks)
        }
        "StopBMCAccess" => confirm(matches!(review.change, Change::CloseConsole)),
        "InstallServer"
        | "StartBMCAccess"
        | "DeleteServer"
        | "UpdateServer"
        | "RebootServer"
        | "StartServer"
        | "StopServer"
        | "MigrateServerToMonthlyOffer"
        | "UpdateServerCommitment"
        | "UpgradeServerCommitment"
        | "AddOptionServer"
        | "DeleteOptionServer" => lifecycle(s, action, review),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn inventory(s: Subject<'_>) -> Result<()> {
    match s.account() {
        AccountScope::Organization(id) if required(s, "organization_id")? == id.as_str() => Ok(()),
        _ => scoped(s),
    }
}

fn lifecycle(s: Subject<'_>, action: &str, review: &MetalReview<'_>) -> Result<()> {
    let observed = review.state.ok_or(ContractError::Intent)?;
    if observed.scheduled_deletion && action != "UpdateServer" {
        return Err(ContractError::Intent);
    }
    match (action, review.change) {
        ("InstallServer", Change::Install(selection)) => {
            confirm(!observed.protected)?;
            install::check(s, selection, true)
        }
        ("DeleteServer", Change::Delete) => confirm(!observed.protected),
        (
            "UpdateServer",
            Change::Update {
                protection,
                cancel_deletion,
                user_data,
            },
        ) => edit(s, observed, protection, cancel_deletion, user_data),
        ("StartServer", Change::Boot(mode)) if observed.power == Stopped => boot(s, mode),
        ("RebootServer", Change::Boot(mode)) if observed.power != Stopped => boot(s, mode),
        ("StopServer", Change::Stop) => confirm(observed.power != Stopped),
        (
            "StartBMCAccess",
            Change::OpenConsole {
                source,
                installed,
                now,
                option_active,
            },
        ) => {
            confirm(option_active && observed.power == Ready)?;
            let available = Timestamp::new(
                installed
                    .seconds()
                    .checked_add(3600)
                    .ok_or(ContractError::Limit)?,
                installed.nanos(),
            )?;
            if now < available {
                return Err(ContractError::Intent);
            }
            let ip = required(s, "ip")?
                .parse::<core::net::Ipv4Addr>()
                .map_err(|_| ContractError::Value)?;
            if ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() || ip.is_loopback() {
                return Err(ContractError::Value);
            }
            confirm(ip == source)
        }
        ("AddOptionServer", Change::AddOption { now, expires_at }) => {
            let actual = match s.get("expires_at") {
                Some(Part::Text(value)) => Some(Timestamp::parse(value)?),
                None | Some(Part::Null) => None,
                _ => return Err(ContractError::Value),
            };
            confirm(actual == expires_at && actual.is_none_or(|value| value > now))
        }
        ("DeleteOptionServer", Change::RemoveOption)
        | ("MigrateServerToMonthlyOffer", Change::MigrateMonthly) => Ok(()),
        ("UpdateServerCommitment", Change::AutoRenew(expected)) => {
            confirm(matches!(s.get("auto_renewal"),Some(Part::Bool(v)) if *v==expected))
        }
        ("UpgradeServerCommitment", Change::Commit(period)) => {
            confirm(required(s, "period")? == period && period != "unknown_period")
        }
        _ => Err(ContractError::Intent),
    }
}

fn edit(
    s: Subject<'_>,
    observed: MetalState,
    protection: Option<bool>,
    cancel: bool,
    user_data: bool,
) -> Result<()> {
    description(s)?;
    let actual = match s.get("protected") {
        Some(Part::Bool(v)) => Some(*v),
        None | Some(Part::Null) => None,
        _ => return Err(ContractError::Value),
    };
    confirm(actual == protection)?;
    // The pinned PATCH documents false for cancellation, not true to schedule.
    match s.get("scheduled_deletion") {
        Some(Part::Bool(false)) => confirm(cancel && observed.scheduled_deletion)?,
        Some(Part::Bool(true)) => return Err(ContractError::Value),
        _ => confirm(!cancel && !observed.scheduled_deletion)?,
    }
    install::cloud_init(s, user_data, false)?;
    let metadata = ["name", "description", "tags", "user_data"]
        .iter()
        .any(|key| s.get(key).is_some_and(|p| !matches!(p, Part::Null)));
    if !metadata && !cancel && actual.is_none_or(|value| value == observed.protected) {
        return Err(ContractError::Missing);
    }
    Ok(())
}

fn boot(s: Subject<'_>, mode: MetalBoot<'_>) -> Result<()> {
    let keys = strings(s, "ssh_key_ids", 100, uuid)?;
    match (mode, s.get("boot_type")) {
        (MetalBoot::Default, None) | (MetalBoot::Normal, Some(Part::Text("normal"))) => {
            confirm(keys.is_empty())
        }
        (MetalBoot::Rescue(expected), Some(Part::Text("rescue"))) => selected(keys, expected),
        _ => Err(ContractError::Intent),
    }
}
