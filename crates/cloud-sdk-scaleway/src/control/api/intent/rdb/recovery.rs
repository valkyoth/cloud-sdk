//! Backup, snapshot and log workflows. None fetch or follow a returned URL.
use super::changes::{bind_path, consent, retention};
use super::*;

fn metadata(fields: Fields<'_>, r: &RdbReview<'_>) -> Result<()> {
    if let Some(name) = fields.optional("name")? {
        label(name)?;
    }
    if let Some(expiry) = fields.optional("expires_at")? {
        retention(r, Some(Timestamp::parse(expiry)?))?;
    }
    Ok(())
}

fn restore(s: Subject<'_>, fields: Fields<'_>, r: &RdbReview<'_>) -> Result<RdbChange> {
    let RdbEvidence::Restore {
        backup,
        database,
        destination,
        target,
        ..
    } = r.evidence
    else {
        return Err(ContractError::Intent);
    };
    bind_path(s, "database_backup_id", backup.as_str())?;
    access::identifier(database)?;
    access::identifier(target)?;
    if fields.text("instance_id")? != destination.as_str()
        || fields.optional("database_name")?.unwrap_or(database) != target
    {
        return Err(ContractError::Scope);
    }
    consent(r.interruption && r.privileges)?;
    retention(r, None)?;
    Ok(RdbChange::Restore)
}

pub(super) fn check(
    s: Subject<'_>,
    fields: Fields<'_>,
    op: &str,
    r: &RdbReview<'_>,
) -> Result<RdbChange> {
    match op {
        "CreateDatabaseBackup" => {
            uuid(fields.text("instance_id")?)?;
            access::identifier(fields.text("database_name")?)?;
            fields.need("expires_at")?;
            metadata(fields, r)?;
            Ok(RdbChange::Capture)
        }
        "RestoreDatabaseBackup" => restore(s, fields, r),
        "CreateSnapshot" => {
            metadata(fields, r)?;
            Ok(RdbChange::Capture)
        }
        "DeleteDatabaseBackup" | "UpdateDatabaseBackup" | "ExportDatabaseBackup" => {
            let RdbEvidence::Backup(backup, _, database) = r.evidence else {
                return Err(ContractError::Intent);
            };
            bind_path(s, "database_backup_id", backup.as_str())?;
            access::identifier(database)?;
            if op == "ExportDatabaseBackup" {
                return Ok(RdbChange::Export);
            }
            update_or_remove(fields, r, op == "DeleteDatabaseBackup")
        }
        "CreateInstanceFromSnapshot" | "DeleteSnapshot" | "UpdateSnapshot" => {
            let RdbEvidence::Snapshot(snapshot, _) = r.evidence else {
                return Err(ContractError::Intent);
            };
            bind_path(s, "snapshot_id", snapshot.as_str())?;
            if op == "CreateInstanceFromSnapshot" {
                consent(r.network && r.privileges)?;
                label(fields.text("instance_name")?)?;
                lifecycle::machine(fields)?;
                return Ok(RdbChange::Duplicate);
            }
            update_or_remove(fields, r, op == "DeleteSnapshot")
        }
        "PrepareInstanceLogs" => {
            // Requests are rounded to whole-day archives by the service.
            let (Some(a), Some(b)) = window(s)? else {
                return Err(ContractError::Missing);
            };
            let seconds = b
                .seconds()
                .checked_sub(a.seconds())
                .ok_or(ContractError::Limit)?;
            const MAX_SECONDS: i64 = 31 * 86_400;
            if seconds > MAX_SECONDS || seconds == MAX_SECONDS && b.nanos() > a.nanos() {
                return Err(ContractError::Limit);
            }
            Ok(RdbChange::Export)
        }
        "PurgeInstanceLogs" => {
            let name = fields.text("log_name")?;
            diagnostics::filename(name)?;
            if name.contains(['*', '?', '%', '[', ']']) {
                return Err(ContractError::Value);
            }
            retention(r, None)?;
            Ok(RdbChange::Purge)
        }
        _ => Err(ContractError::Route),
    }
}

fn update_or_remove(fields: Fields<'_>, r: &RdbReview<'_>, remove: bool) -> Result<RdbChange> {
    if remove {
        retention(r, None)?;
        Ok(RdbChange::Delete)
    } else {
        metadata(fields, r)?;
        Ok(RdbChange::Configure)
    }
}
