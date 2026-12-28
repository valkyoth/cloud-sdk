use super::*;
use crate::endpoint::ReturnedUrl;
use crate::identity::ResourceName;

pub(super) fn order(s: Subject<'_>, batch: bool, review: &MetalOrder<'_>) -> Result<()> {
    let config = if batch {
        let nested = object(
            s,
            s.get("common_configuration")
                .ok_or(ContractError::Missing)?,
        )?;
        if required(nested, "zone")? != zone(s)?.as_str() {
            return Err(ContractError::Scope);
        }
        let configs = array(s, "servers", 100)?;
        if configs.is_empty() {
            return Err(ContractError::Missing);
        }
        confirm(configs.len() == review.batch.len())?;
        for (index, (config, expected)) in configs.iter().zip(review.batch).enumerate() {
            let config = object(s, config)?;
            let name = required(config, "hostname")?;
            hostname(name)?;
            confirm(name == *expected)?;
            if review
                .batch
                .iter()
                .take(index)
                .any(|p| p.eq_ignore_ascii_case(name))
            {
                return Err(ContractError::Duplicate);
            }
            description(config)?;
        }
        nested
    } else {
        confirm(review.batch.is_empty())?;
        s
    };
    if u32::try_from(review.batch.len().max(1)).map_err(|_| ContractError::Limit)?
        > review.available
    {
        return Err(ContractError::Limit);
    }
    request::inventory(config)?;
    uuid(required(config, "offer_id")?)?;
    confirm(required(config, "offer_id")? == review.offer_id)?;
    let name = required(config, "name")?;
    label(name, 255)?;
    confirm(name == review.name)?;
    description(config)?;
    selected(strings(config, "option_ids", 100, uuid)?, review.options)?;
    let period = config
        .get("commitment_period")
        .map(Part::text)
        .transpose()?;
    confirm(period == review.period && period != Some("unknown_period"))?;
    confirm(matches!(config.get("protected"), Some(Part::Bool(true))) == review.protected)?;
    cloud_init(config, review.user_data, false)?;
    match (config.get("install"), review.installation) {
        (Some(input), Some(plan)) => check(object(s, input)?, plan, false),
        (None, None) => Ok(()),
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn check(s: Subject<'_>, review: &MetalInstall<'_>, reinstall: bool) -> Result<()> {
    let os = required(s, "os_id")?;
    uuid(os)?;
    let host = required(s, "hostname")?;
    hostname(host)?;
    confirm(review.os_id == os && review.hostname == host)?;
    let keys = strings(s, "ssh_key_ids", 100, uuid)?;
    if keys.is_empty() {
        return Err(ContractError::Missing);
    }
    selected(keys, review.ssh_keys)?;

    for key in ["user", "service_user"] {
        if let Some(Part::Text(value)) = s.get(key) {
            label(value, 128)?;
        }
    }
    for key in ["password", "service_password"] {
        if let Some(Part::Text(value)) = s.get(key) {
            confirm(review.credentials)?;
            label(value, 4096)?;
        }
    }
    if reinstall {
        cloud_init(s, review.user_data, true)?;
    } else {
        // During creation user_data belongs to the enclosing configuration.
        confirm(!review.user_data)?;
    }
    let persistent = matches!(s.get("network_boot_persistent"), Some(Part::Bool(true)));
    match (s.get("network_boot_url"), review.network_boot) {
        (Some(Part::Text(value)), Some((url, flag))) => {
            confirm(*value == url && flag == persistent)?;
            ReturnedUrl::new(value).map_err(|_| ContractError::Value)?;
        }
        (None | Some(Part::Null), None) if !persistent => {}
        _ => return Err(ContractError::Intent),
    }
    if s.get("partitioning_schema").is_some() {
        layout::request(s, review.disks)?;
    } else {
        confirm(review.disks.is_empty())?;
    }
    Ok(())
}

pub(super) fn cloud_init(s: Subject<'_>, reviewed: bool, file: bool) -> Result<()> {
    let bytes = match s.get("user_data") {
        None | Some(Part::Null) => return confirm(!reviewed),
        Some(Part::Bytes(bytes)) if !file => *bytes,
        Some(part) if file => {
            let value = object(s, part)?;
            let name = required(value, "name")?;
            ResourceName::new(name).map_err(|_| ContractError::Value)?;
            label(name, 255)?;
            let mime = required(value, "content_type")?;
            label(mime, 128)?;
            if !mime.contains('/') || !mime.is_ascii() {
                return Err(ContractError::Value);
            }
            let Some(Part::Bytes(bytes)) = value.get("content") else {
                return Err(ContractError::Missing);
            };
            *bytes
        }
        _ => return Err(ContractError::Value),
    };
    confirm(reviewed)?;
    if bytes.len() > 262_144 {
        return Err(ContractError::Limit);
    }
    if bytes.is_empty() {
        return Err(ContractError::Missing);
    }
    Ok(())
}
