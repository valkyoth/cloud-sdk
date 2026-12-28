use super::*;

pub(super) fn change(
    s: Subject<'_>,
    b: BodyFields<'_>,
    action: &str,
    review: &ComputeIntent<'_>,
) -> Result<()> {
    match action {
        "DeleteServer" => {
            return if review.can_remove()? == Stopped {
                Ok(())
            } else {
                Err(ContractError::Intent)
            };
        }
        "ServerAction" => return lifecycle(b, review),
        "UpdateServer" => {
            if b.has("commercial_type") {
                review.require(Effect::Resize)?;
                if !matches!(review.server, Some((Stopped, _, false))) {
                    return Err(ContractError::Intent);
                }
            }
            if b.has("volumes") || b.has("private_nics") || b.has("public_ips") {
                review.require(Effect::Replace)?;
            }
            if let Some(group) = b.nested("security_group")? {
                id(group.require("id")?)?;
                review.require(Effect::NetworkPolicy)?;
            }
            if b.flag("routed_ip_enabled") == Some(true) {
                review.require(Effect::RoutedIp)?;
            }
        }
        "CreateServer" => {
            if b.value("image").is_none() && !b.has("volumes") {
                return Err(ContractError::Missing);
            }
            if b.has("public_ip") && b.has("public_ips") {
                return Err(ContractError::Combination);
            }
        }
        _ => return Err(ContractError::Route),
    }
    if let Some(label) = b.text("name")?
        && !label
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b' ' | b'-'))
    {
        return Err(ContractError::Value);
    }
    if b.flag("routed_ip_enabled") == Some(true) && b.flag("enable_ipv6") == Some(true) {
        return Err(ContractError::Combination);
    }
    if let Some(Part::Map(items)) = b.get("volumes") {
        volumes(
            items,
            b.value("image").is_some(),
            s.path("server_id").is_some(),
        )?;
    }
    Ok(())
}

fn lifecycle(b: BodyFields<'_>, review: &ComputeIntent<'_>) -> Result<()> {
    let action = b.require("action")?;
    if review.action != Some(action) {
        return Err(ContractError::Intent);
    }
    if action != "backup" && (b.has("name") || b.has("volumes"))
        || action != "enable_routed_ip" && b.has("disable_ipv6")
    {
        return Err(ContractError::Combination);
    }
    match (action, review.power()?) {
        ("poweron", Stopped | StoppedInPlace)
        | ("poweroff", Running | StoppedInPlace)
        | ("stop_in_place" | "reboot", Running) => Ok(()),
        ("terminate", _) => {
            review.can_remove()?;
            review.require(Effect::Cascade)
        }
        ("backup", Running | Stopped | StoppedInPlace) => {
            if let Some(Part::Map(items)) = b.get("volumes") {
                if items.is_empty() {
                    return Err(ContractError::Missing);
                }
                for (volume, _) in items {
                    id(volume)?;
                }
            }
            Ok(())
        }
        ("enable_routed_ip", Stopped) => review.require(Effect::RoutedIp),
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn attachment(
    s: Subject<'_>,
    b: BodyFields<'_>,
    action: &str,
    review: &ComputeIntent<'_>,
) -> Result<()> {
    let field = if action.ends_with("Volume") {
        "volume_id"
    } else {
        "filesystem_id"
    };
    let resource = b.require(field)?;
    let server = path(s, "server_id")?;
    if resource == server {
        return Err(ContractError::Combination);
    }
    if b.flag("boot") == Some(true) && review.power()? != Stopped {
        return Err(ContractError::Intent);
    }
    review.relationship(resource, action.starts_with("Detach").then_some(server))
}

// Keys are sorted as strings by Dictionary, so compare numeric indexes with
// the number of unique canonical keys rather than assuming lexical order.
fn volumes(items: &[(&str, Part<'_>)], image: bool, updating: bool) -> Result<()> {
    if items.is_empty() {
        return Err(ContractError::Missing);
    }
    let mut boot = false;
    for (n, (slot, part)) in items.iter().enumerate() {
        let index = usize::try_from(crate::wire::scalar::parse_u32(slot)?)
            .map_err(|_| ContractError::Value)?;
        if index >= items.len() {
            return Err(ContractError::Value);
        }
        let disk = BodyFields::object(part)?;
        if disk.flag("boot") == Some(true) && core::mem::replace(&mut boot, true) {
            return Err(ContractError::Combination);
        }
        let existing = disk.text("id")?;
        let source = disk.text("base_snapshot")?;
        let typ = disk.text("volume_type")?;
        let size = disk.value("size").is_some();
        let named = disk.value("name").is_some();
        if let Some(existing) = existing {
            if source.is_some() || size || named {
                return Err(ContractError::Combination);
            }
            for (_, earlier) in items.iter().take(n) {
                if BodyFields::object(earlier)?.text("id")? == Some(existing) {
                    return Err(ContractError::Duplicate);
                }
            }
        } else if source.is_some() {
            if !named || typ.is_none() {
                return Err(ContractError::Missing);
            }
            if size && typ == Some("l_ssd") {
                return Err(ContractError::Combination);
            }
        } else if (!image || index != 0 || updating) && (!named || !size || typ.is_none()) {
            return Err(ContractError::Missing);
        }
    }
    Ok(())
}
