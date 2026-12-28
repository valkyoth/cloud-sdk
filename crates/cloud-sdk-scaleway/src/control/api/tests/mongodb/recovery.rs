use super::*;
use backups::{EXPIRES, backup, restore, snapshot};

fn change() -> Change<'static> {
    Change::Restore {
        now: now(),
        occupied: &[("reserved", None), ("pending", None)],
    }
}

#[test]
fn cross_project_track_or_source_snapshot_evidence_fails_before_network() -> Result<()> {
    let source = parent()?;
    let old = alpha_parent()?;
    let other_instance = scope().exchange(
        v1::GetInstance::request(COPY)?,
        Method::Get,
        &format!("{V1}/instances/{COPY}"),
        None,
        &instance().replace(ID, COPY),
    );
    let other = Case {
        account: AccountScope::OrganizationProject {
            organization: ok(OrganizationId::new(ORG)),
            project: ok(ProjectId::new(NETWORK)),
        },
        ..scope()
    };
    let foreign = other.exchange(
        v1::GetInstance::request(COPY)?,
        Method::Get,
        &format!("{V1}/instances/{COPY}"),
        None,
        &instance().replace(ID, COPY).replace(PROJECT, NETWORK),
    );
    let saved = backup(&source, &snapshot())?;
    let types = nodes()?;
    let req = restore("recovery")?;
    let checked = review(&req).nodes(&types).change(change());
    approved(&checked).rejects(&req, ContractError::Intent);
    approved(&checked.instance(&source)).rejects(&req, ContractError::Intent);
    for invalid in [
        checked.instance(&foreign).snapshot(&saved),
        checked.instance(&other_instance).snapshot(&saved),
        checked.alpha_instance(&old).snapshot(&saved),
    ] {
        approved(&invalid).rejects(&req, ContractError::Scope);
    }
    let old_types = alpha_nodes()?;
    approved(
        &checked
            .instance(&source)
            .snapshot(&saved)
            .alpha_nodes(&old_types),
    )
    .rejects(&req, ContractError::Scope);
    let wrong = v1::RestoreSnapshot::request(COPY, "recovery", NODE, 3, "sbs_5k")?;
    approved(
        &review(&wrong)
            .instance(&source)
            .snapshot(&saved)
            .nodes(&types)
            .change(change()),
    )
    .rejects(&wrong, ContractError::Scope);
    let delete = v1::DeleteSnapshot::request(SNAP)?;
    approved(
        &review(&delete)
            .instance(&other_instance)
            .snapshot(&saved)
            .change(Change::DeleteSnapshot),
    )
    .rejects(&delete, ContractError::Scope);
    Ok(())
}

#[test]
fn cannot_restore_expired_busy_incomplete_or_conflicting_snapshots() -> Result<()> {
    let db = parent()?;
    let types = nodes()?;
    let req = restore("recovery")?;
    let checked = review(&req).instance(&db).nodes(&types).change(change());
    for item in [
        snapshot().replace("ready", "creating"),
        snapshot().replace("ready", "restoring"),
        snapshot().replace("ready", "locked"),
        snapshot().replace("ready", "error"),
        snapshot().replace("ready", "deleting"),
        snapshot().replace("ready", "unknown_status"),
        snapshot().replace(EXPIRES, "2025-06-15T00:00:00Z"),
        snapshot().replace(EXPIRES, "2025-06-14T23:59:59Z"),
        snapshot().replace("2025-06-10", "2025-07-12"),
        snapshot().replace("orders", "recovery"),
    ] {
        let saved = backup(&db, &item)?;
        approved(&checked.snapshot(&saved)).rejects(&req, ContractError::Intent);
    }
    let missing = backup(&db, &snapshot().replace("expires_at", "unknown"))?;
    approved(&checked.snapshot(&missing)).rejects(&req, ContractError::Missing);
    let saved = backup(&db, &snapshot())?;
    for name in ["orders", "ORDERS", "reserved", "pending"] {
        let target = restore(name)?;
        approved(
            &review(&target)
                .instance(&db)
                .snapshot(&saved)
                .nodes(&types)
                .change(change()),
        )
        .rejects(&target, ContractError::Intent);
    }
    for (count, kind, error) in [
        (2, "sbs_5k", ContractError::Value),
        (3, "unknown_type", ContractError::Value),
        (3, "sbs_15k", ContractError::Intent),
    ] {
        let bad = v1::RestoreSnapshot::request(SNAP, "recovery", NODE, count, kind)?;
        approved(
            &review(&bad)
                .instance(&db)
                .snapshot(&saved)
                .nodes(&types)
                .change(change()),
        )
        .rejects(&bad, error);
    }
    Ok(())
}

#[test]
fn snapshot_views_require_known_provenance_valid_dates_and_scoped_ids() -> Result<()> {
    let source = parent()?;
    let request = v1::GetSnapshot::request(SNAP)?;
    let checked = review(&request).instance(&source);
    let path = format!("{V1}/snapshots/{SNAP}");
    for data in [
        snapshot().replace(SNAP, COPY),
        snapshot().replace(ID, COPY),
        snapshot().replace("fr-par", "nl-ams"),
        snapshot().replace("5000000000", "0"),
        snapshot().replace("5000000000", "18446744073709551616"),
        snapshot().replace(EXPIRES, "2024-06-10T00:00:00Z"),
        snapshot().replace("instance_id", "other"),
        snapshot().replace("sbs_5k", "unknown_type"),
        snapshot().replace("daily", &format!("daily\",\"project_id\":\"{ORG}")),
        snapshot().replace(
            "daily",
            &format!("daily\",\"srn\":\"srn://mongodb.scw.eu/regions/fr-par/snapshots/{COPY}"),
        ),
    ] {
        approved(&checked).rejects_body(&request, &path, &data);
    }
    use v1::ListSnapshots as List;
    let list = List::request()?.with(List::PROJECT_ID, PROJECT)?;
    approved(&review(&list)).rejects(&list, ContractError::Intent);
    let inventory = [ok(ResourceId::new(ID))];
    approved(&review(&list).snapshot_inventory(&inventory)).rejects_body(
        &list,
        &format!("{V1}/snapshots?project_id={PROJECT}"),
        &format!(
            r#"{{"snapshots":[{},{}],"total_count":2}}"#,
            snapshot(),
            snapshot().replace(ID, COPY).replace(SNAP, END)
        ),
    );
    let filter = List::request()?.with(List::INSTANCE_ID, ID)?;
    approved(&review(&filter).instance(&source)).rejects(&filter, ContractError::Scope);
    Ok(())
}

#[test]
fn no_empty_patch_elapsed_expiry_or_implicit_snapshot_permissions() -> Result<()> {
    let db = parent()?;
    let saved = backup(&db, &snapshot())?;
    let empty = v1::UpdateSnapshot::request(SNAP)?;
    approved(
        &review(&empty)
            .instance(&db)
            .snapshot(&saved)
            .change(Change::UpdateSnapshot { now: now() }),
    )
    .rejects(&empty, ContractError::Missing);
    let blocked = v1::CreateSnapshot::request(ID, "daily")?
        .with(v1::CreateSnapshot::EXPIRES_AT, "2025-06-15T02:00:00+02:00")?;
    approved(
        &review(&blocked)
            .instance(&db)
            .change(Change::CreateSnapshot { now: now() }),
    )
    .rejects(&blocked, ContractError::Value);
    let ongoing = backup(&db, &snapshot().replace("ready", "restoring"))?;
    let removal = v1::DeleteSnapshot::request(SNAP)?;
    approved(
        &review(&removal)
            .instance(&db)
            .snapshot(&ongoing)
            .change(Change::DeleteSnapshot),
    )
    .rejects(&removal, ContractError::Intent);
    Ok(())
}

#[test]
fn renaming_a_backup_cannot_rewrite_source_metadata() -> Result<()> {
    let source = parent()?;
    let before = backup(&source, &snapshot())?;
    let request = v1::UpdateSnapshot::request(SNAP)?.with(v1::UpdateSnapshot::NAME, "next")?;
    let checked = review(&request)
        .instance(&source)
        .snapshot(&before)
        .change(Change::UpdateSnapshot { now: now() });
    let next = snapshot().replace("daily", "next");
    for data in [
        next.replace("orders", "other"),
        next.replace(NODE, "other"),
        next.replace("sbs_5k", "sbs_15k"),
        next.replace("5000000000", "9000000000"),
        next.replace("2025-06-10", "2025-06-09"),
        next.replace("2026-07-14", "2025-07-14"),
    ] {
        delivery::failed(
            approved(&checked),
            &request,
            Method::Patch,
            &format!("{V1}/snapshots/{SNAP}"),
            r#"{"name":"next"}"#,
            &data,
            false,
        )?;
    }
    Ok(())
}
