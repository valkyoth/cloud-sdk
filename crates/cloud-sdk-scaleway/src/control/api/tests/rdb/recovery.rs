use super::*;

#[test]
fn logical_backup_lifecycle_keeps_artifact_and_restore_destination_distinct() -> Result<()> {
    let path = format!("backups/{BACKUP}");
    let create = || CreateDatabaseBackup::request(DB, "shop", "nightly", EXPIRES);
    write(
        &review(&create()?, RdbChange::Capture).retention(time(START), Some(time(END))),
        create()?,
        Method::Post,
        "backups",
        Some(&format!(
            r#"{{"instance_id":"{DB}","database_name":"shop","name":"nightly","expires_at":"{EXPIRES}"}}"#
        )),
        &backup(),
    );
    let export = || ExportDatabaseBackup::request(BACKUP);
    write(
        &review(&export()?, RdbChange::Export).evidence(origin()),
        export()?,
        Method::Post,
        &format!("{path}/export"),
        Some("{}"),
        &backup(),
    );
    let update =
        || UpdateDatabaseBackup::request(BACKUP)?.with(UpdateDatabaseBackup::NAME, "verified");
    write(
        &review(&update()?, RdbChange::Configure).evidence(origin()),
        update()?,
        Method::Patch,
        &path,
        Some(r#"{"name":"verified"}"#),
        &backup().replace("nightly", "verified"),
    );
    let recover = || {
        RestoreDatabaseBackup::request(BACKUP, OTHER)?
            .with(RestoreDatabaseBackup::DATABASE_NAME, "staging")
    };
    write(
        &review(&recover()?, RdbChange::Restore)
            .evidence(restore())
            .retention(time(END), None)
            .privileges()
            .interruption(),
        recover()?,
        Method::Post,
        &format!("{path}/restore"),
        Some(&format!(
            r#"{{"database_name":"staging","instance_id":"{OTHER}"}}"#
        )),
        &backup().replace("ready", "restoring"),
    );
    let delete = || DeleteDatabaseBackup::request(BACKUP);
    write(
        &review(&delete()?, RdbChange::Delete)
            .evidence(origin())
            .retention(time(END), None),
        delete()?,
        Method::Delete,
        &path,
        None,
        &backup().replace("ready", "deleting"),
    );
    Ok(())
}

#[test]
fn snapshots_capture_expiry_update_restore_and_delete() -> Result<()> {
    let path = format!("snapshots/{SNAPSHOT}");
    let capture = || CreateSnapshot::request(DB, "nightly");
    write(
        &review(&capture()?, RdbChange::Capture),
        capture()?,
        Method::Post,
        &format!("instances/{DB}/snapshots"),
        Some(r#"{"name":"nightly"}"#),
        &snapshot(),
    );
    let source = RdbEvidence::Snapshot(id(SNAPSHOT), id(DB));
    let update = || UpdateSnapshot::request(SNAPSHOT)?.with(UpdateSnapshot::EXPIRES_AT, EXPIRES);
    write(
        &review(&update()?, RdbChange::Configure)
            .evidence(source)
            .retention(time(START), Some(time(END))),
        update()?,
        Method::Patch,
        &path,
        Some(&format!(r#"{{"expires_at":"{EXPIRES}"}}"#)),
        &snapshot(),
    );
    let copy = || {
        CreateInstanceFromSnapshot::request(SNAPSHOT, "orders")?
            .with(CreateInstanceFromSnapshot::NODE_TYPE, "db-pro2-xxs")
    };
    write(
        &review(&copy()?, RdbChange::Duplicate)
            .evidence(source)
            .network_change()
            .privileges(),
        copy()?,
        Method::Post,
        &format!("{path}/create-instance"),
        Some(r#"{"instance_name":"orders","node_type":"db-pro2-xxs"}"#),
        &instance().replace(DB, OTHER),
    );
    let delete = || DeleteSnapshot::request(SNAPSHOT);
    write(
        &review(&delete()?, RdbChange::Delete)
            .evidence(source)
            .retention(time(END), None),
        delete()?,
        Method::Delete,
        &path,
        None,
        &snapshot().replace("ready", "deleting"),
    );
    Ok(())
}

#[test]
fn prepare_json_log_metadata_then_named_purge_returns_no_body() -> Result<()> {
    let prepare = || PrepareInstanceLogs::request(DB, START, END);
    write(
        &review(&prepare()?, RdbChange::Export),
        prepare()?,
        Method::Post,
        &format!("instances/{DB}/prepare-logs"),
        Some(&format!(r#"{{"start_date":"{START}","end_date":"{END}"}}"#)),
        &format!(r#"{{"instance_logs":[{}]}}"#, log()),
    );
    let purge = || PurgeInstanceLogs::request(DB, "postgresql.log");
    write(
        &review(&purge()?, RdbChange::Purge).retention(time(END), None),
        purge()?,
        Method::Post,
        &format!("instances/{DB}/purge-logs"),
        Some(r#"{"log_name":"postgresql.log"}"#),
        "",
    );
    Ok(())
}

#[test]
fn log_export_is_windowed_bounded_and_never_treated_as_archive_bytes() -> Result<()> {
    for (start, end, error) in [
        (END, START, ContractError::Combination),
        (
            START,
            "2026-02-01T00:00:00.000000001Z",
            ContractError::Limit,
        ),
    ] {
        let req = PrepareInstanceLogs::request(DB, start, end)?;
        approved(&review(&req, RdbChange::Export)).rejects(&req, error);
    }
    let req = PrepareInstanceLogs::request(DB, START, END)?;
    let proof = review(&req, RdbChange::Export);
    for bad in [
        String::from("PK archive body"),
        format!(r#"{{"instance_logs":[{},{}]}}"#, log(), log()),
        format!(
            r#"{{"instance_logs":[{}]}}"#,
            log().replace(DOWNLOAD, "file:///other")
        ),
    ] {
        delivery::rejected(&req, &proof, &bad)?;
    }
    for name in ["*", "../other", "a/b", "*.log"] {
        let purge = PurgeInstanceLogs::request(DB, name)?;
        approved(&review(&purge, RdbChange::Purge).retention(time(END), None))
            .rejects(&purge, ContractError::Value);
    }
    Ok(())
}
