use super::*;
use backups::{
    GetBackup as Get, GetProgress as Progress, ListBackupItems as Items, ListBackups as List,
    ListRecentProgresses as Recent, RestoreBackup as Full, RestoreBackupItems as Partial,
};
const SNAP: &str = "snapshot-1";
const BACKUP: &str = r#"{"id":"snapshot-1","size":"2048","total_items":2,"status":"active","created_at":"2025-01-01T00:00:00Z"}"#;
const GROUPS: &str = r#"[{"type":"web","items":[{"id":"item-a","name":"public_html/index.html","size":"1024","type":"web","status":"active"}]},{"type":"db","items":[{"id":"item-b","name":"shop","size":"512","type":"db","status":"active"}]}]"#;

fn listing() -> String {
    format!(r#"{{"total_count":2,"groups":{GROUPS}}}"#)
}

#[test]
fn restores_bind_parent_contents_and_byte_budget() -> Result<()> {
    let source = get(&active())?;
    let plan = source.data()?;
    let base = format!("{BASE}/hostings/{HOST}");
    let query = List::request(HOST)?
        .with(List::PAGE, 1)?
        .with(List::PAGE_SIZE, 5)?
        .with(List::ORDER_BY, "created_at_desc")?;
    let selected_list = selected::<List>(&plan, Change::Observe);
    cx(&selected_list).rejects(&query, Denied);
    one(&sensitive(&selected_list).exchange(
        query,
        Method::Get,
        &format!("{base}/backups?page=1&page_size=5&order_by=created_at_desc"),
        None,
        &page("backups", BACKUP),
    ));
    let choice = selected::<Get>(&plan, Change::Backup(SNAP));
    sensitive(&choice).rejects(&Get::request(HOST, "other")?, Denied);
    bad(
        sensitive(&choice),
        Get::request(HOST, SNAP)?,
        &BACKUP.replace(SNAP, "other"),
        Scope,
    );
    let response = sensitive(&choice).exchange(
        Get::request(HOST, SNAP)?,
        Method::Get,
        &format!("{base}/backups/{SNAP}"),
        None,
        BACKUP,
    );
    let backup = response.data()?;
    let approval = HostingRestore {
        hosting: HOST,
        id: SNAP,
        snapshot: &backup,
        max_bytes: 2048,
        items: None,
    };
    let full = selected::<Full>(&plan, Change::Restore(&approval));
    let restored = sensitive(&full).exchange(
        Full::request(HOST, SNAP)?,
        Method::Post,
        &format!("{base}/backups/{SNAP}/restore"),
        Some("{}"),
        r#"{"progress_id":"job-1"}"#,
    );
    assert!(
        restored
            .data()?
            .get(backups::RestoreBackupResponse::PROGRESS_ID)?
            .required()?
            .inspect(|s| s == "job-1")?
    );
    let short = HostingRestore {
        max_bytes: 2047,
        ..approval
    };
    sensitive(&full.change(Change::Restore(&short))).rejects(&Full::request(HOST, SNAP)?, Limit);
    let inventory = selected::<Items>(&plan, Change::Backup(SNAP));
    let path = format!("{base}/backup-items?backup_id=snapshot-1");
    let items = sensitive(&inventory).exchange(
        Items::request(HOST, SNAP)?,
        Method::Get,
        &path,
        None,
        &listing(),
    );
    let groups = items.data()?;
    let ids = &["item-b", "item-a"];
    let selective = HostingRestore {
        items: Some((ids, &groups)),
        ..approval
    };
    let choice = selected::<Partial>(&plan, Change::Restore(&selective));
    let _ = sensitive(&choice).exchange(
        Partial::request(HOST, ids)?,
        Method::Post,
        &format!("{base}/restore-backup-items"),
        Some(r#"{"item_ids":["item-b","item-a"]}"#),
        r#"{"progress_id":"job-2"}"#,
    );
    sensitive(&choice).rejects(&Partial::request(HOST, &["item-a"])?, Denied);
    sensitive(&choice.change(Change::Restore(&approval)))
        .rejects(&Partial::request(HOST, ids)?, Denied);
    for (keys, error) in [
        (["item-a", "item-a"], Duplicate),
        (["item-a", "other"], Scope),
    ] {
        let selected = HostingRestore {
            items: Some((&keys, &groups)),
            ..approval
        };
        sensitive(&choice.change(Change::Restore(&selected)))
            .rejects(&Partial::request(HOST, &keys)?, error);
    }
    let damaged = sensitive(&inventory).exchange(
        Items::request(HOST, SNAP)?,
        Method::Get,
        &path,
        None,
        &listing().replace("active", "damaged"),
    );
    let damaged = damaged.data()?;
    let damaged = HostingRestore {
        items: Some((ids, &damaged)),
        ..approval
    };
    sensitive(&choice.change(Change::Restore(&damaged)))
        .rejects(&Partial::request(HOST, ids)?, Scope);
    let capped = HostingRestore {
        max_bytes: 1535,
        ..selective
    };
    sensitive(&choice.change(Change::Restore(&capped)))
        .rejects(&Partial::request(HOST, ids)?, Limit);
    for (reply, error) in [
        (listing().replace("item-b", "item-a"), Duplicate),
        (listing().replace("public_html", ".."), Value),
        (listing().replace("public_html", "%2e%2e"), Value),
        (listing().replace("count\":2", "count\":1"), Value),
        (
            listing().replacen("\"web\"", "\"ssl_certificate\"", 1),
            Scope,
        ),
    ] {
        bad(
            sensitive(&inventory),
            Items::request(HOST, SNAP)?,
            &reply,
            error,
        );
    }
    Ok(())
}

#[test]
fn partial_completion_is_not_success_or_replay_permission() -> Result<()> {
    let source = get(&active())?;
    let plan = source.data()?;
    let base = format!("{BASE}/hostings/{HOST}/progresses");
    let _=sensitive(&selected::<Recent>(&plan,Change::Observe)).exchange(Recent::request(HOST)?,Method::Get,&base,None,
        r#"{"progresses":[{"id":"job-1","status":"processing","percentage":"77","backup_items_count":"2"}]}"#);
    let choice = selected::<Progress>(&plan, Change::Progress("job-1"));
    let query = || Progress::request(HOST, "job-1");
    let case = sensitive(&choice);
    for (status, expected) in [
        ("completed", HostingProgress::Completed),
        ("partially_completed", HostingProgress::Partial),
        ("aborted", HostingProgress::Failed),
        ("pending", HostingProgress::Running),
        ("future", HostingProgress::Unknown),
    ] {
        let reply = format!(
            r#"{{"id":"job-1","percentage":100,"status":"{status}","backup_item_groups":{GROUPS}}}"#
        );
        let response = case.exchange(
            query()?,
            Method::Get,
            &format!("{base}/job-1"),
            None,
            &reply,
        );
        assert_eq!(response.data()?.hosting_progress()?, expected);
    }
    let reply = r#"{"id":"job-1","percentage":99,"status":"completed"}"#;
    bad(case, query()?, reply, Value);
    bad(case, query()?, &reply.replace("99", "101"), Value);
    bad(
        case,
        query()?,
        &reply.replace("99", "100").replace("job-1", "other"),
        Scope,
    );
    Ok(())
}
