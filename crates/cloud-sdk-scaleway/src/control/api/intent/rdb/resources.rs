//! Only bind identifiers present in the source. A child ID does not imply a
//! project, and the old singular endpoint is not a full endpoint observation.
use super::*;
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};
use core::net::Ipv4Addr;

pub(super) fn scope(s: Subject<'_>, v: &Value) -> Result<()> {
    check_account(s.account(), v)?;
    if let Some(value) = v.get("region")? {
        equal(value, region(s)?.as_str())?;
    }
    Ok(())
}

pub(super) fn identity(s: Subject<'_>, v: &Value, path: &str) -> Result<()> {
    scope(s, v)?;
    let id = v.required("id")?;
    checked(id, uuid)?;
    if let Some(expected) = s.path(path) {
        echo(id, expected)?;
    }
    Ok(())
}

fn ownership(s: Subject<'_>, v: &Value) -> Result<()> {
    for (field, bound) in [
        ("organization_id", s.account().organization().is_some()),
        ("project_id", s.account().project().is_some()),
    ] {
        if let Some(id) = v.get(field)? {
            checked(id, uuid)?;
        } else if bound {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

pub(super) fn instance(s: Subject<'_>, v: &Value) -> Result<()> {
    identity(s, v, "instance_id")?;
    instance_fields(s, v)
}

pub(super) fn instance_fields(s: Subject<'_>, v: &Value) -> Result<()> {
    ownership(s, v)?;
    for key in ["name", "status", "engine", "node_type"] {
        checked(v.required(key)?, label)?;
    }
    if let Some(Part::Array(wanted)) = s.query("tags") {
        let tags = v.required("tags")?.array()?;
        limit(tags.len(), 256)?;
        if !tags
            .iter()
            .any(|tag| wanted.iter().any(|field| echo(tag, field).is_ok()))
        {
            return Err(ContractError::Scope);
        }
    }
    if let Some(encryption) = v.get("encryption")? {
        let enabled = encryption.required("enabled")?.boolean()?;
        if let Some(key) = present(encryption, "kms_key_id")? {
            checked(key, uuid)?;
            if !enabled {
                return Err(ContractError::Combination);
            }
        }
    }
    if let Some(volume) = v.get("volume")? {
        checked(volume.required("type")?, label)?;
        validation::unsigned(volume.required("size")?)?;
    }
    for field in ["settings", "init_settings"] {
        if let Some(settings) = v.get(field)? {
            catalog::settings(settings)?;
        }
    }
    if let Some(schedule) = v.get("backup_schedule")? {
        let disabled = schedule.required("disabled")?.boolean()?;
        for key in ["frequency", "retention"] {
            if !disabled && schedule.required(key)?.unsigned()? == 0 {
                return Err(ContractError::Value);
            }
        }
    }
    if let Some(mode) = v.get("high_availability_mode")?
        && let Some(cluster) = v.get("is_ha_cluster")?
    {
        let enabled = cluster.boolean()?;
        if mode.with_text(|m| match m {
            "disabled" => enabled,
            "single_zone" | "multiple_zone" => !enabled,
            _ => false,
        })? {
            return Err(ContractError::Combination);
        }
    }
    let maintenance = v
        .get("maintenances")?
        .map(Value::array)
        .transpose()?
        .unwrap_or_default();
    limit(maintenance.len(), 256)?;
    for event in maintenance {
        maintenance_event(event)?;
    }
    if matches!(s.query("has_maintenances"), Some(Part::Bool(true))) && maintenance.is_empty() {
        return Err(ContractError::Scope);
    }
    if let Some(versions) = v.get("upgradable_version")? {
        let versions = versions.array()?;
        limit(versions.len(), 256)?;
        for (i, version) in versions.iter().enumerate() {
            checked(version.required("id")?, uuid)?;
            unique(prior(versions, i)?, version, &["id"])?;
        }
    }
    if let Some(legacy) = v.get("endpoint")? {
        endpoint_fields(s, legacy)?;
        if let Some(id) = legacy.get("id")? {
            checked(id, uuid)?;
        }
    }
    endpoints(s, v, false)?;
    if let Some(items) = v.get("read_replicas")? {
        let items = items.array()?;
        limit(items.len(), 256)?;
        for (i, item) in items.iter().enumerate() {
            identity(s, item, "")?;
            unique(prior(items, i)?, item, &["id"])?;
            replica_fields(s, item)?;
            same(item.required("instance_id")?, v.required("id")?)?;
        }
    }
    Ok(())
}

pub(super) fn maintenance_event(event: &Value) -> Result<()> {
    checked(event.required("status")?, label)?;
    diagnostics::chronology(event, "starts_at", "stops_at")
}

pub(super) fn replica(s: Subject<'_>, v: &Value) -> Result<()> {
    identity(s, v, "read_replica_id")?;
    replica_fields(s, v)
}

fn replica_fields(s: Subject<'_>, v: &Value) -> Result<()> {
    checked(v.required("instance_id")?, uuid)?;
    checked(v.required("status")?, label)?;
    if same(v.required("id")?, v.required("instance_id")?).is_ok() {
        return Err(ContractError::Scope);
    }
    endpoints(s, v, true)
}

fn endpoints(s: Subject<'_>, v: &Value, replica: bool) -> Result<()> {
    let Some(list) = v.get("endpoints")? else {
        return Ok(());
    };
    let items = list.array()?;
    // One public and one private attachment per resource.
    limit(items.len(), 2)?;
    for (i, item) in items.iter().enumerate() {
        endpoint(s, item)?;
        let prior = prior(items, i)?;
        unique(prior, item, &["id"])?;
        let private = present(item, "private_network")?.is_some();
        let forbidden = if replica {
            "load_balancer"
        } else {
            "direct_access"
        };
        if present(item, forbidden)?.is_some() {
            return Err(ContractError::Combination);
        }
        for old in prior {
            if private == present(old, "private_network")?.is_some() {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn endpoint(s: Subject<'_>, v: &Value) -> Result<()> {
    identity(s, v, "endpoint_id")?;
    endpoint_fields(s, v)
}

pub(super) fn service_ip(text: &str) -> Result<Ipv4Addr> {
    let (ip, bits) = text.split_once('/').ok_or(ContractError::Value)?;
    if crate::wire::scalar::parse_u32(bits)? > 32 {
        return Err(ContractError::Value);
    }
    ip.parse().map_err(|_| ContractError::Value)
}

fn endpoint_fields(s: Subject<'_>, v: &Value) -> Result<()> {
    let port = u16::try_from(v.required("port")?.unsigned()?).map_err(|_| ContractError::Value)?;
    if port == 0 {
        return Err(ContractError::Value);
    }
    let address = match (present(v, "ip")?, present(v, "hostname")?) {
        (Some(ip), None) => Some(
            ip.with_text(str::parse::<Ipv4Addr>)?
                .map_err(|_| ContractError::Value)?,
        ),
        (None, Some(dns)) => {
            if !dns.with_text(|host| {
                EndpointIdentity::new(EndpointScheme::Https, host, port, "/").is_ok()
            })? {
                return Err(ContractError::Value);
            }
            None
        }
        _ => return Err(ContractError::Combination),
    };
    if let Some(private) = present(v, "private_network")? {
        checked(private.required("private_network_id")?, uuid)?;
        if let Some(zone) = private.get("zone")? {
            let zone = zone
                .with_text(Zone::parse)?
                .map_err(|_| ContractError::Value)?;
            if zone.region() != region(s)? {
                return Err(ContractError::Scope);
            }
        }
        if let Some(ip) = private.get("service_ip")? {
            let service = ip.with_text(service_ip)??;
            if address.is_some_and(|host| host != service) {
                return Err(ContractError::Scope);
            }
        }
    }
    Ok(())
}
