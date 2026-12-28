use super::*;

pub(super) const EXPIRES: &str = "2026-07-14T09:30:00Z";
pub(super) const RESTORE: &str = r#"{"instance_name":"recovery","node_type":"mgdb-pro2-l","node_amount":3,"volume_type":"sbs_5k"}"#;

pub(super) fn snapshot() -> String {
    format!(
        r#"{{
        "id":"{SNAP}","instance_id":"{ID}","name":"daily","instance_name":"orders",
        "status":"ready","size_bytes":"5000000000","node_type":"{NODE}",
        "region":"fr-par","created_at":"2025-06-10T00:00:00Z","expires_at":"{EXPIRES}",
        "volume_type":"sbs_5k"
    }}"#
    )
}

fn alpha_snapshot() -> String {
    snapshot()
        .replace("size_bytes", "size")
        .replace(r#""sbs_5k""#, r#"{"type":"sbs_5k"}"#)
}

pub(super) fn backup(
    db: &ControlResponse<v1::GetInstance>,
    reply: &str,
) -> Result<ControlResponse<v1::GetSnapshot>> {
    Ok(exchange!(
        v1::GetSnapshot::request(SNAP)?,
        |r| r.instance(db),
        Get,
        &format!("{V1}/snapshots/{SNAP}"),
        None,
        reply
    ))
}

pub(super) fn restored() -> String {
    instance()
        .replace(ID, COPY)
        .replace("orders", "recovery")
        .replace("ready", "provisioning")
}

pub(super) fn restore(name: &str) -> Result<Record<'_, v1::RestoreSnapshot>> {
    v1::RestoreSnapshot::request(SNAP, name, NODE, 3, "sbs_5k")
}

#[test]
fn create_rename_and_remove_snapshot_from_project_scoped_source() -> Result<()> {
    use v1::{CreateSnapshot as Create, ListSnapshots as List, UpdateSnapshot as Update};
    let db = parent()?;
    let path = format!("{V1}/snapshots");
    let _ = exchange!(
        Create::request(ID, "daily")?.with(Create::EXPIRES_AT, EXPIRES)?,
        |r| r
            .instance(&db)
            .change(Change::CreateSnapshot { now: now() }),
        Post,
        &path,
        Some(&format!(
            r#"{{"instance_id":"{ID}","name":"daily","expires_at":"{EXPIRES}"}}"#
        )),
        &snapshot()
            .replace("ready", "creating")
            .replace("09:30:00Z", "11:30:00+02:00")
    );
    let page = exchange!(
        List::request()?
            .with(List::INSTANCE_ID, ID)?
            .with(List::NAME, "dai")?
            .with(List::ORDER_BY, "expires_at_asc")?
            .with(List::ORGANIZATION_ID, ORG)?
            .with(List::PROJECT_ID, PROJECT)?
            .with(List::PAGE, 1)?
            .with(List::PAGE_SIZE, 2)?,
        |r| r.instance(&db),
        Get,
        &format!(
            "{path}?instance_id={ID}&name=dai&order_by=expires_at_asc&organization_id={ORG}&project_id={PROJECT}&page=1&page_size=2"
        ),
        None,
        &format!(r#"{{"snapshots":[{}],"total_count":1}}"#, snapshot())
    );
    assert_eq!(page.page().and_then(Page::total), Some(1));
    let before = backup(&db, &snapshot())?;
    let path = format!("{path}/{SNAP}");
    let _ = exchange!(
        Update::request(SNAP)?
            .with(Update::NAME, "weekly")?
            .with(Update::EXPIRES_AT, "2027-07-14T09:30:00Z")?,
        |r| r
            .instance(&db)
            .snapshot(&before)
            .change(Change::UpdateSnapshot { now: now() }),
        Patch,
        &path,
        Some(r#"{"name":"weekly","expires_at":"2027-07-14T09:30:00Z"}"#),
        &snapshot()
            .replace("daily", "weekly")
            .replace("2026-", "2027-")
    );
    let _ = exchange!(
        v1::DeleteSnapshot::request(SNAP)?,
        |r| r
            .instance(&db)
            .snapshot(&before)
            .change(Change::DeleteSnapshot),
        Delete,
        &path,
        None,
        &snapshot().replace("ready", "deleting")
    );
    Ok(())
}

#[test]
fn restore_creates_a_new_instance_with_catalog_and_backup_evidence() -> Result<()> {
    let db = parent()?;
    let before = backup(&db, &snapshot())?;
    let types = nodes()?;
    let occupied = [
        ("orders", Some(ok(ResourceId::new(ID)))),
        ("reserved", None),
    ];
    let result = exchange!(
        restore("recovery")?,
        |r| r
            .instance(&db)
            .snapshot(&before)
            .nodes(&types)
            .change(Change::Restore {
                now: now(),
                occupied: &occupied
            }),
        Post,
        &format!("{V1}/snapshots/{SNAP}/restore"),
        Some(RESTORE),
        &restored()
    );
    assert!(
        result
            .data()?
            .get(v1::Instance::ID)?
            .required()?
            .inspect(|id| id == COPY)?
    );
    let sources = [ok(ResourceId::new(ID))];
    let page = exchange!(
        v1::ListSnapshots::request()?.with(v1::ListSnapshots::PROJECT_ID, PROJECT)?,
        |r| r.snapshot_inventory(&sources),
        Get,
        &format!("{V1}/snapshots?project_id={PROJECT}"),
        None,
        &format!(r#"{{"snapshots":[{}],"total_count":1}}"#, snapshot())
    );
    assert_eq!(page.page().map(Page::count), Some(1));
    Ok(())
}

#[test]
fn alpha_snapshot_path_post_update_and_nested_restore_volume() -> Result<()> {
    use alpha::{
        CreateSnapshot as Create, ListSnapshots as List,
        RestoreSnapshotRequestVolumeDetails as Disk,
    };
    let db = alpha_parent()?;
    let item = alpha_snapshot();
    let _ = exchange!(
        Create::request(ID, "daily")?.with(Create::EXPIRES_AT, EXPIRES)?,
        |r| r
            .alpha_instance(&db)
            .change(Change::CreateSnapshot { now: now() }),
        Post,
        &format!("{ALPHA}/instances/{ID}/snapshots"),
        Some(&format!(r#"{{"name":"daily","expires_at":"{EXPIRES}"}}"#)),
        &item
    );
    let page = exchange!(
        List::request()?
            .with(List::INSTANCE_ID, ID)?
            .with(List::NAME, "daily")?
            .with(List::ORDER_BY, "created_at_desc")?
            .with(List::ORGANIZATION_ID, ORG)?
            .with(List::PROJECT_ID, PROJECT)?
            .with(List::PAGE, 1)?
            .with(List::PAGE_SIZE, 2)?,
        |r| r.alpha_instance(&db),
        Get,
        &format!(
            "{ALPHA}/snapshots?instance_id={ID}&name=daily&order_by=created_at_desc&organization_id={ORG}&project_id={PROJECT}&page=1&page_size=2"
        ),
        None,
        &format!(r#"{{"snapshots":[{item}],"total_count":1}}"#)
    );
    assert_eq!(page.page().map(Page::count), Some(1));
    let path = format!("{ALPHA}/snapshots/{SNAP}");
    let before = exchange!(
        alpha::GetSnapshot::request(SNAP)?,
        |r| r.alpha_instance(&db),
        Get,
        &path,
        None,
        &item
    );
    let _ = exchange!(
        alpha::UpdateSnapshot::request(SNAP)?.with(alpha::UpdateSnapshot::NAME, "weekly")?,
        |r| r
            .alpha_instance(&db)
            .alpha_snapshot(&before)
            .change(Change::UpdateSnapshot { now: now() }),
        Post,
        &path,
        Some(r#"{"name":"weekly"}"#),
        &item.replace("daily", "weekly")
    );
    let types = alpha_nodes()?;
    let occupied = [("orders", Some(ok(ResourceId::new(ID))))];
    let volume = Disk::object()?.with(Disk::VOLUME_TYPE, "sbs_5k")?;
    let _ = exchange!(
        alpha::RestoreSnapshot::request(SNAP, "recovery", NODE, 1, &volume)?,
        |r| r
            .alpha_instance(&db)
            .alpha_snapshot(&before)
            .alpha_nodes(&types)
            .change(Change::Restore {
                now: now(),
                occupied: &occupied
            }),
        Post,
        &format!("{path}/restore"),
        Some(
            r#"{"instance_name":"recovery","node_type":"mgdb-pro2-l","node_number":1,"volume":{"volume_type":"sbs_5k"}}"#
        ),
        &legacy().replace(ID, COPY).replace("orders", "recovery")
    );
    let _ = exchange!(
        alpha::DeleteSnapshot::request(SNAP)?,
        |r| r
            .alpha_instance(&db)
            .alpha_snapshot(&before)
            .change(Change::DeleteSnapshot),
        Delete,
        &path,
        None,
        &item.replace("ready", "deleting")
    );
    Ok(())
}
