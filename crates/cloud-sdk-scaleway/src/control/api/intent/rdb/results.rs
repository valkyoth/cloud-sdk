//! Validate what the API actually returns. A mutation acknowledgement does
//! not establish that its asynchronous work completed or even started.
use super::*;

pub(super) fn check(s: Subject<'_>, spec: &Spec, name: &str, v: &Value) -> Result<()> {
    changes::route(spec, name)?;
    let Approval::Rdb(r) = s.intent.approval else {
        return Err(ContractError::Intent);
    };
    resources::scope(s, v)?;
    let fields = Fields(s.fields);
    match name {
        "AddInstanceSettings" | "DeleteInstanceSettings" | "SetInstanceSettings" => {
            settings(fields, v, "settings")
        }
        "AddInstanceACLRules" | "DeleteInstanceACLRules" | "SetInstanceACLRules" => {
            acls(fields, v, name)
        }
        "CreateDatabase" => {
            catalog::database(s, v)?;
            echo(v.required("name")?, fields.need("name")?)?;
            if v.required("managed")?.boolean()? {
                return Err(ContractError::Scope);
            }
            Ok(())
        }
        "CreateUser" | "UpdateUser" => {
            catalog::user(v)?;
            echo(
                v.required("name")?,
                s.get("name").ok_or(ContractError::Missing)?,
            )?;
            let admin = match (fields.boolean("is_admin")?, r.evidence) {
                (Some(expected), _) => expected,
                (None, RdbEvidence::User { admin, .. }) => admin,
                _ => return Err(ContractError::Intent),
            };
            boolean(v, "is_admin", admin)
        }
        "SetPrivilege" => {
            catalog::privilege(s, v)?;
            for key in ["user_name", "database_name", "permission"] {
                echo(v.required(key)?, fields.need(key)?)?;
            }
            Ok(())
        }
        "CreateInstance"
        | "CloneInstance"
        | "CreateInstanceFromSnapshot"
        | "PromoteReadReplica"
        | "DeleteInstance"
        | "RestartInstance"
        | "UpgradeInstance"
        | "UpdateInstance" => instance(s, name, v, fields, r),
        "ApplyInstanceMaintenance" => {
            resources::maintenance_event(v)?;
            let RdbEvidence::Maintenance { start, stop, .. } = r.evidence else {
                return Err(ContractError::Intent);
            };
            timestamp(v, "starts_at", start)?;
            timestamp(v, "stops_at", stop)
        }
        "CreateReadReplica"
        | "CreateReadReplicaEndpoint"
        | "DeleteReadReplica"
        | "ResetReadReplica" => {
            resources::replica(s, v)?;
            let primary = match r.evidence {
                RdbEvidence::ReplicaCount(id, _) if name == "CreateReadReplica" => id,
                RdbEvidence::Replica { primary, .. } if name != "CreateReadReplica" => primary,
                _ => return Err(ContractError::Intent),
            };
            equal(v.required("instance_id")?, primary.as_str())?;
            if let Some(zone) = fields.boolean("same_zone")? {
                boolean(v, "same_zone", zone)?;
            }
            if name != "DeleteReadReplica" {
                network::topology(fields, v, true, r)?;
            }
            Ok(())
        }
        "CreateEndpoint" => {
            resources::endpoint(s, v)?;
            network::attached(fields.child("endpoint_spec")?, v)
        }
        "MigrateEndpoint" => resources::endpoint(s, v),
        "CreateDatabaseBackup"
        | "UpdateDatabaseBackup"
        | "DeleteDatabaseBackup"
        | "ExportDatabaseBackup"
        | "RestoreDatabaseBackup" => {
            diagnostics::backup(s, v)?;
            let (origin, database) = match (name, r.evidence) {
                ("CreateDatabaseBackup", _) => {
                    (fields.text("instance_id")?, fields.text("database_name")?)
                }
                (
                    "RestoreDatabaseBackup",
                    RdbEvidence::Restore {
                        source, database, ..
                    },
                ) => (source.as_str(), database),
                (_, RdbEvidence::Backup(_, source, database)) => (source.as_str(), database),
                _ => return Err(ContractError::Intent),
            };
            equal(v.required("instance_id")?, origin)?;
            equal(v.required("database_name")?, database)?;
            metadata(fields, v)
        }
        "CreateSnapshot" | "UpdateSnapshot" | "DeleteSnapshot" => {
            diagnostics::snapshot(s, v)?;
            if name == "CreateSnapshot" {
                echo(
                    v.required("instance_id")?,
                    s.path("instance_id").ok_or(ContractError::Missing)?,
                )?;
            } else {
                let RdbEvidence::Snapshot(_, source) = r.evidence else {
                    return Err(ContractError::Intent);
                };
                equal(v.required("instance_id")?, source.as_str())?;
            }
            metadata(fields, v)
        }
        "PrepareInstanceLogs" => {
            let logs = v.required("instance_logs")?.array()?;
            limit(logs.len(), 1024)?;
            for (i, log) in logs.iter().enumerate() {
                diagnostics::log(s, log)?;
                unique(prior(logs, i)?, log, &["id"])?;
            }
            Ok(())
        }
        // The five 204 operations must never enter a JSON success path.
        _ => Err(ContractError::Route),
    }
}

fn metadata(fields: Fields<'_>, v: &Value) -> Result<()> {
    if let Some(name) = fields.get("name") {
        echo(v.required("name")?, name)?;
    }
    if let Some(expiry) = fields.optional("expires_at")? {
        timestamp(v, "expires_at", Timestamp::parse(expiry)?)?;
    }
    Ok(())
}

fn timestamp(v: &Value, key: &str, expected: Timestamp) -> Result<()> {
    if v.required(key)?.with_text(Timestamp::parse)?? != expected {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn boolean(v: &Value, key: &str, expected: bool) -> Result<()> {
    if v.required(key)?.boolean()? != expected {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn settings(fields: Fields<'_>, v: &Value, name: &str) -> Result<()> {
    let list = v.required(name)?;
    catalog::settings(list)?;
    if fields.get(name).is_some() {
        for expected in fields.list(name)? {
            let item = Fields::object(expected)?;
            let key = item.text("name")?;
            let mut found = false;
            for setting in list.array()? {
                if setting.required("name")?.with_text(|text| text == key)? {
                    echo(setting.required("value")?, item.need("value")?)?;
                    found = true;
                }
            }
            if !found {
                return Err(ContractError::Scope);
            }
        }
    }
    Ok(())
}

fn acls(fields: Fields<'_>, v: &Value, name: &str) -> Result<()> {
    let items = v.required("rules")?.array()?;
    limit(items.len(), 256)?;
    for (i, item) in items.iter().enumerate() {
        catalog::acl(item)?;
        let network = item.required("ip")?.with_text(catalog::network)??;
        for old in prior(items, i)? {
            if old.required("ip")?.with_text(catalog::network)?? == network {
                return Err(ContractError::Duplicate);
            }
        }
    }
    if fields.get("rules").is_some() {
        let expected = fields.list("rules")?;
        if name == "SetInstanceACLRules" && items.len() != expected.len() {
            return Err(ContractError::Scope);
        }
        for rule in expected {
            let wanted = catalog::network(Fields::object(rule)?.text("ip")?)?;
            let mut found = false;
            for item in items {
                if item.required("ip")?.with_text(catalog::network)?? == wanted {
                    equal(item.required("action")?, "allow")?;
                    equal(item.required("direction")?, "inbound")?;
                    found = true;
                }
            }
            if !found {
                return Err(ContractError::Scope);
            }
        }
    }
    Ok(())
}

fn distinct(v: &Value, old: &str) -> Result<()> {
    if v.required("id")?.with_text(|id| id == old)? {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn instance(
    s: Subject<'_>,
    name: &str,
    v: &Value,
    fields: Fields<'_>,
    r: &RdbReview<'_>,
) -> Result<()> {
    let replacement = name == "UpgradeInstance"
        && (fields.get("upgradable_version_id").is_some()
            || fields.get("major_upgrade_workflow").is_some());
    if name == "CloneInstance" || replacement {
        // Engine-version upgrades can provision a replacement, unlike a
        // resize. Its new ID must be reconciled, not treated as the old one.
        resources::identity(s, v, "")?;
        resources::instance_fields(s, v)?;
        if name == "CloneInstance" {
            distinct(
                v,
                s.path("instance_id")
                    .ok_or(ContractError::Missing)?
                    .text()?,
            )?;
        }
    } else {
        resources::instance(s, v)?;
    }
    match name {
        "CreateInstanceFromSnapshot" => {
            let RdbEvidence::Snapshot(_, source) = r.evidence else {
                return Err(ContractError::Intent);
            };
            distinct(v, source.as_str())?;
            echo(v.required("name")?, fields.need("instance_name")?)?;
        }
        "PromoteReadReplica" => {
            let RdbEvidence::Replica { primary, .. } = r.evidence else {
                return Err(ContractError::Intent);
            };
            distinct(v, primary.as_str())?;
        }
        "CreateInstance" => {
            echo(v.required("engine")?, fields.need("engine")?)?;
            if fields.get("encryption").is_some() {
                let expected = fields.child("encryption")?;
                let observed = v.required("encryption")?;
                boolean(
                    observed,
                    "enabled",
                    expected.boolean("enabled")?.ok_or(ContractError::Missing)?,
                )?;
                if let Some(key) = expected.get("kms_key_id") {
                    echo(observed.required("kms_key_id")?, key)?;
                }
            }
            if fields.get("init_settings").is_some() {
                settings(fields, v, "init_settings")?;
            }
            network::topology(fields, v, false, r)?;
        }
        _ => (),
    }
    if let Some(name) = fields.get("name") {
        echo(v.required("name")?, name)?;
    }
    // An upgrade may still be running; do not infer convergence from 200.
    if name != "UpgradeInstance"
        || v.required("status")?
            .with_text(|status| status == "ready")?
    {
        for key in ["node_type", "high_availability_mode"] {
            if let Some(part) = fields.get(key) {
                echo(v.required(key)?, part)?;
            }
        }
        for key in ["is_ha_cluster", "enable_ha"] {
            if let Some(enabled) = fields.boolean(key)? {
                boolean(v, "is_ha_cluster", enabled)?;
            }
        }
        if let Some(enabled) = fields.boolean("enable_encryption")? {
            boolean(v.required("encryption")?, "enabled", enabled)?;
        }
        for (key, field) in [("volume_size", "size"), ("volume_type", "type")] {
            if let Some(part) = fields.get(key) {
                echo(v.required("volume")?.required(field)?, part)?;
            }
        }
    }
    if fields.get("tags").is_some() {
        let expected = fields.list("tags")?;
        let actual = v.required("tags")?.array()?;
        if expected.len() != actual.len()
            || expected
                .iter()
                .any(|tag| !actual.iter().any(|item| echo(item, tag).is_ok()))
        {
            return Err(ContractError::Scope);
        }
    }
    schedule(fields, v)
}

fn schedule(fields: Fields<'_>, v: &Value) -> Result<()> {
    for key in ["is_backup_schedule_disabled", "disable_backup"] {
        if let Some(disabled) = fields.boolean(key)? {
            boolean(v.required("backup_schedule")?, "disabled", disabled)?;
        }
    }
    for (key, field) in [
        ("backup_schedule_frequency", "frequency"),
        ("backup_schedule_retention", "retention"),
    ] {
        if let Some(value) = fields.get(key) {
            echo(v.required("backup_schedule")?.required(field)?, value)?;
        }
    }
    if let Some(same_region) = fields.boolean("backup_same_region")? {
        boolean(v, "backup_same_region", same_region)?;
    }
    if fields.get("logs_policy").is_some() {
        let policy = fields.child("logs_policy")?;
        for key in ["max_age_retention", "total_disk_retention"] {
            if let Some(value) = policy.get(key) {
                echo(v.required("logs_policy")?.required(key)?, value)?;
            }
        }
    }
    Ok(())
}
