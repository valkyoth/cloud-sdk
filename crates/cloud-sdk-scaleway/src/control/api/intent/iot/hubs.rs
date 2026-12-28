use super::*;
use Action::*;

fn plan(value: &str) -> Result<()> {
    match value {
        "plan_shared" | "plan_dedicated" | "plan_ha" => Ok(()),
        _ => Err(ContractError::Value),
    }
}

pub(super) fn check(s: Subject<'_>, hub: &View<'_, m::Hub>, id: &str) -> Result<()> {
    observed(hub.get(m::Hub::ID)?, id)?;
    observed(hub.get(m::Hub::REGION)?, Region::FrPar.as_str())?;
    observed(
        hub.get(m::Hub::PROJECT_ID)?,
        s.account().project().ok_or(ContractError::Scope)?.as_str(),
    )?;
    if let Some(org) = s.account().organization() {
        observed(hub.get(m::Hub::ORGANIZATION_ID)?, org.as_str())?;
    }
    Ok(())
}

pub(super) fn available(s: Subject<'_>, hub: &View<'_, m::Hub>, id: &str) -> Result<()> {
    check(s, hub, id)?;
    if !hub
        .get(m::Hub::STATUS)?
        .required()?
        .inspect(|v| v == "ready")?
        || !hub.get(m::Hub::ENABLED)?.required()?
    {
        return Err(ContractError::Intent);
    }
    if hub.get(m::Hub::DEVICE_COUNT)?.required()? >= 10_000 {
        return Err(ContractError::Limit);
    }
    Ok(())
}

fn stable(hub: &View<'_, m::Hub>) -> Result<bool> {
    let enabled = hub.get(m::Hub::ENABLED)?.required()?;
    let status = if enabled { "ready" } else { "disabled" };
    if !hub
        .get(m::Hub::STATUS)?
        .required()?
        .inspect(|v| v == status)?
    {
        return Err(ContractError::Intent);
    }
    Ok(enabled)
}

fn settings(
    s: Subject<'_>,
    wanted: &HubSettings<'_>,
    old: Option<&View<'_, m::Hub>>,
) -> Result<()> {
    plan(wanted.plan)?;
    filters::literal(wanted.prefix)?;
    for (name, field, target, default) in [
        ("name", m::Hub::NAME, wanted.name, None),
        ("product_plan", m::Hub::PRODUCT_PLAN, wanted.plan, None),
        (
            "events_topic_prefix",
            m::Hub::EVENTS_TOPIC_PREFIX,
            wanted.prefix,
            Some("$SCW/events"),
        ),
    ] {
        if let Some(value) = text(s, name)? {
            same(value == target)?;
        } else if let Some(before) = old {
            observed(before.get(field)?, target)?;
        } else {
            same(default == Some(target))?;
        }
    }
    for (name, field, target) in [
        (
            "disable_events",
            m::Hub::DISABLE_EVENTS,
            wanted.disable_events,
        ),
        (
            "enable_device_auto_provisioning",
            m::Hub::ENABLE_DEVICE_AUTO_PROVISIONING,
            wanted.provision,
        ),
    ] {
        let value = match (flag(s, name)?, old) {
            (Some(v), _) => v,
            (_, Some(before)) => before.get(field)?.required()?,
            _ => false,
        };
        same(value == target)?;
    }
    if wanted.provision
        && !old
            .ok_or(ContractError::Intent)?
            .get(m::Hub::HAS_CUSTOM_CA)?
            .required()?
    {
        return Err(ContractError::Intent);
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, op: &str, r: Review<'_>) -> Result<Credentials> {
    if s.get("twins_graphite_config").is_some() {
        return Err(ContractError::Combination);
    }
    match (op, r.action) {
        ("ListHubs", Hubs) => {
            if s.query("project_id").is_none() {
                return Err(ContractError::Scope);
            }
        }
        ("CreateHub", CreateHub(target)) => settings(s, target, None)?,
        ("GetHub", InspectHub) => {}
        ("GetHubCA", InspectHub) => return Ok(Credentials::InspectAuthority),
        (
            "SetHubCA",
            InstallAuthority {
                before,
                ca,
                challenge,
            },
        ) => {
            check(s, before, r.parent()?)?;
            stable(before)?;
            // Rotating the CA also changes who could self-enroll. Require a
            // separate decision to stop and then re-enable provisioning.
            if before
                .get(m::Hub::ENABLE_DEVICE_AUTO_PROVISIONING)?
                .required()?
            {
                return Err(ContractError::Intent);
            }
            bind(s, "ca_cert_pem", ca)?;
            bind(s, "challenge_cert_pem", challenge)?;
            credentials::authority(ca, challenge)?;
            return Ok(Credentials::ReplaceAuthority);
        }
        (
            "UpdateHub",
            ChangeHub {
                before,
                settings: target,
            },
        ) => {
            check(s, before, r.parent()?)?;
            stable(before)?;
            settings(s, target, Some(before))?;
        }
        ("DeleteHub", DestroyHub { before, devices }) => {
            check(s, before, r.parent()?)?;
            if flag(s, "delete_devices")?.unwrap_or(false) != devices
                || !devices && before.get(m::Hub::DEVICE_COUNT)?.required()? != 0
            {
                return Err(ContractError::Intent);
            }
        }
        ("EnableHub" | "DisableHub", PowerHub(before)) => {
            check(s, before, r.parent()?)?;
            if stable(before)? == (op == "EnableHub") {
                return Err(ContractError::Intent);
            }
        }
        _ => return Err(ContractError::Intent),
    }
    Ok(Credentials::None)
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value, r: Review<'_>) -> Result<()> {
    match op {
        "ListHubs" => page(data, "hubs", "id", 100, |v| hub(s, v, r)),
        "GetHubCA" => credentials::public(data.required("ca_cert_pem")?),
        "CreateHub" | "GetHub" | "UpdateHub" | "EnableHub" | "DisableHub" | "SetHubCA" => {
            hub(s, data, r)
        }
        _ => Err(ContractError::Route),
    }
}

fn hub(s: Subject<'_>, item: &Value, r: Review<'_>) -> Result<()> {
    resource(s, item, "hubs", "hub_id", None)?;
    item.required("region")?;
    item.required("project_id")?;
    item.required("organization_id")?;
    item.required("product_plan")?.with_text(plan)??;
    let enabled = item.required("enabled")?.boolean()?;
    let status = item.required("status")?;
    status.with_text(|v| {
        label(v, 64)?;
        if matches!((v, enabled), ("ready", false) | ("disabled", true)) {
            return Err(ContractError::Combination);
        }
        Ok(())
    })??;
    if let Some(value) = item.get("endpoint")? {
        equal(value, "iot.fr-par.scw.cloud")?;
    } else if enabled {
        return Err(ContractError::Missing);
    }
    let devices = validation::unsigned(item.required("device_count")?)?;
    let connected = validation::unsigned(item.required("connected_device_count")?)?;
    if connected > devices {
        return Err(ContractError::Value);
    }
    let managed = !item.required("has_custom_ca")?.boolean()?;
    let provision = item
        .required("enable_device_auto_provisioning")?
        .boolean()?;
    if provision && managed || optional(item, "twins_graphite_config")?.is_some() {
        return Err(ContractError::Combination);
    }
    let prefix = item.required("events_topic_prefix")?;
    prefix.with_text(filters::literal)??;
    let disabled = item.required("disable_events")?.boolean()?;
    match r.action {
        CreateHub(_) if !managed => return Err(ContractError::Scope),
        InstallAuthority { .. } if managed || provision => return Err(ContractError::Scope),
        PowerHub(before) | InstallAuthority { before, .. } => {
            let was_enabled = before.get(m::Hub::ENABLED)?.required()?;
            if matches!(r.action, PowerHub(_)) {
                same(status.with_text(|v| {
                    matches!(
                        (!was_enabled, v),
                        (true, "enabling" | "ready" | "error")
                            | (false, "disabling" | "disabled" | "error")
                    )
                })?)?;
            } else {
                same(enabled == was_enabled)?;
            }
            same(
                provision
                    == before
                        .get(m::Hub::ENABLE_DEVICE_AUTO_PROVISIONING)?
                        .required()?,
            )?;
            same(disabled == before.get(m::Hub::DISABLE_EVENTS)?.required()?)?;
            for (field, key) in [
                (m::Hub::NAME, "name"),
                (m::Hub::PRODUCT_PLAN, "product_plan"),
                (m::Hub::EVENTS_TOPIC_PREFIX, "events_topic_prefix"),
            ] {
                before
                    .get(field)?
                    .required()?
                    .inspect(|v| equal(item.required(key)?, v))??;
            }
        }
        CreateHub(target)
        | ChangeHub {
            settings: target, ..
        } => {
            equal(item.required("name")?, target.name)?;
            equal(item.required("product_plan")?, target.plan)?;
            equal(prefix, target.prefix)?;
            same(disabled == target.disable_events && provision == target.provision)?;
        }
        _ => {}
    }
    if let ChangeHub { before, .. } | PowerHub(before) = r.action {
        same(managed != before.get(m::Hub::HAS_CUSTOM_CA)?.required()?)?;
    }
    if let ChangeHub { before, .. } = r.action {
        same(enabled == before.get(m::Hub::ENABLED)?.required()?)?;
    }
    Ok(())
}
