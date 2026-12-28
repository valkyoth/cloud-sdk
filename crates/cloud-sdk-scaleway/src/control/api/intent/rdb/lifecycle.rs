//! Reviewed provisioning, availability and upgrade decisions.
use super::changes::{bind_path, consent, retention};
use super::*;

pub(super) fn machine(fields: Fields<'_>) -> Result<()> {
    if let Some(node) = fields.optional("node_type")? {
        label(node)?;
    }
    let enabled = fields.boolean("is_ha_cluster")?;
    if let Some(mode) = fields.optional("high_availability_mode")? {
        let ha = match mode {
            "single_zone" | "multiple_zone" => true,
            "disabled" => false,
            _ => return Err(ContractError::Value),
        };
        if enabled.is_some_and(|flag| flag != ha) {
            return Err(ContractError::Combination);
        }
    }
    Ok(())
}

fn create(s: Subject<'_>, fields: Fields<'_>, r: &RdbReview<'_>) -> Result<()> {
    consent(r.network && r.privileges)?;
    let owner = if s.account().project().is_some() {
        "project_id"
    } else {
        "organization_id"
    };
    if fields.get(owner).is_none() {
        return Err(ContractError::Scope);
    }
    for key in ["name", "engine", "node_type"] {
        label(fields.text(key)?)?;
    }
    machine(fields)?;
    access::identifier(fields.text("user_name")?)?;
    access::password(fields.text("password")?)?;
    if fields.get("tags").is_some() {
        unique_text(fields.list("tags")?, label)?;
    }
    if fields.get("init_settings").is_some() {
        access::settings(fields.list("init_settings")?, None)?;
    }
    if fields.get("init_endpoints").is_some() {
        network::specs(fields.list("init_endpoints")?, false, false, false)?;
    }
    if fields.boolean("disable_backup")? == Some(true) {
        if fields.get("backup_same_region").is_some() {
            return Err(ContractError::Combination);
        }
        retention(r, None)?;
    }
    match (fields.optional("volume_type")?, fields.get("volume_size")) {
        (None | Some("lssd"), None) => (),
        (Some("bssd" | "sbs_5k" | "sbs_15k"), Some(Part::Unsigned(1..))) => (),
        _ => return Err(ContractError::Combination),
    }
    if fields.get("encryption").is_some() {
        let encryption = fields.child("encryption")?;
        let enabled = encryption
            .boolean("enabled")?
            .ok_or(ContractError::Missing)?;
        if let Some(key) = encryption.optional("kms_key_id")? {
            uuid(key)?;
            if !enabled {
                return Err(ContractError::Combination);
            }
        }
    }
    Ok(())
}

fn update(fields: Fields<'_>, r: &RdbReview<'_>) -> Result<()> {
    if let Some(name) = fields.optional("name")? {
        label(name)?;
    }
    if fields.get("tags").is_some() {
        unique_text(fields.list("tags")?, label)?;
    }
    let disabled = fields.boolean("is_backup_schedule_disabled")? == Some(true);
    let mut schedule = false;
    for key in [
        "backup_schedule_frequency",
        "backup_schedule_retention",
        "backup_schedule_start_hour",
    ] {
        if let Some(value) = fields.get(key) {
            schedule = true;
            let number = value.integer()?;
            if !(if key == "backup_schedule_start_hour" {
                (0..=23).contains(&number)
            } else {
                number > 0
            }) {
                return Err(ContractError::Value);
            }
        }
    }
    if disabled && (schedule || fields.get("backup_same_region").is_some()) {
        return Err(ContractError::Combination);
    }
    if fields.get("logs_policy").is_some() {
        let policy = fields.child("logs_policy")?;
        if policy.count() == 0 {
            return Err(ContractError::Missing);
        }
        for key in ["max_age_retention", "total_disk_retention"] {
            if let Some(part) = policy.get(key)
                && part.integer()? <= 0
            {
                return Err(ContractError::Value);
            }
        }
    }
    if disabled
        || schedule
        || fields.get("logs_policy").is_some()
        || fields.get("backup_same_region").is_some()
    {
        retention(r, None)?;
    }
    Ok(())
}

fn version(s: Subject<'_>, target: &str, r: &RdbReview<'_>) -> Result<()> {
    let RdbEvidence::Version(instance, candidate) = r.evidence else {
        return Err(ContractError::Intent);
    };
    bind_path(s, "instance_id", instance.as_str())?;
    if target != candidate.as_str() {
        return Err(ContractError::Scope);
    }
    // A replacement may carry over credentials and expose new endpoints.
    consent(r.network && r.privileges)
}

fn upgrade(s: Subject<'_>, fields: Fields<'_>, r: &RdbReview<'_>) -> Result<()> {
    consent(r.interruption)?;
    if fields.count() != 1 {
        return Err(ContractError::Combination);
    }
    if let Some(node) = fields.optional("node_type")? {
        return label(node);
    }
    if let Some(id) = fields.optional("upgradable_version_id")? {
        return version(s, id, r);
    }
    if fields.get("major_upgrade_workflow").is_some() {
        let workflow = fields.child("major_upgrade_workflow")?;
        workflow
            .boolean("with_endpoints")?
            .ok_or(ContractError::Missing)?;
        return version(s, workflow.text("upgradable_version_id")?, r);
    }
    if let Some(Part::Unsigned(size)) = fields.get("volume_size") {
        let RdbEvidence::Volume {
            instance,
            current,
            maximum,
            chunk,
        } = r.evidence
        else {
            return Err(ContractError::Intent);
        };
        bind_path(s, "instance_id", instance.as_str())?;
        if current == 0
            || *size <= current
            || *size > maximum
            || chunk == 0
            || !size.is_multiple_of(chunk)
        {
            return Err(ContractError::Value);
        }
        return Ok(());
    }
    if matches!(
        fields.optional("volume_type")?,
        Some("lssd" | "bssd" | "sbs_5k" | "sbs_15k")
    ) || matches!(
        fields.optional("high_availability_mode")?,
        Some("single_zone" | "multiple_zone")
    ) || fields.boolean("enable_ha")? == Some(true)
        || fields.boolean("enable_encryption")? == Some(true)
    {
        return Ok(());
    }
    Err(ContractError::Value)
}

pub(super) fn check(
    s: Subject<'_>,
    fields: Fields<'_>,
    op: &str,
    r: &RdbReview<'_>,
) -> Result<RdbChange> {
    Ok(match op {
        "CreateInstance" => {
            create(s, fields, r)?;
            RdbChange::Provision
        }
        "CloneInstance" => {
            consent(r.network && r.privileges)?;
            label(fields.text("name")?)?;
            machine(fields)?;
            RdbChange::Duplicate
        }
        "UpdateInstance" => {
            update(fields, r)?;
            RdbChange::Configure
        }
        "UpgradeInstance" => {
            upgrade(s, fields, r)?;
            RdbChange::Upgrade
        }
        "ApplyInstanceMaintenance" => {
            let RdbEvidence::Maintenance {
                instance,
                start,
                stop,
                now,
            } = r.evidence
            else {
                return Err(ContractError::Intent);
            };
            bind_path(s, "instance_id", instance.as_str())?;
            consent(r.interruption && start <= now && now < stop)?;
            RdbChange::Maintenance
        }
        "DeleteInstance" => {
            consent(r.interruption && r.network)?;
            retention(r, None)?;
            RdbChange::Delete
        }
        "RenewInstanceCertificate" => {
            consent(r.interruption)?;
            RdbChange::Renew
        }
        "RestartInstance" => {
            consent(r.interruption)?;
            RdbChange::Restart
        }
        _ => return Err(ContractError::Route),
    })
}
