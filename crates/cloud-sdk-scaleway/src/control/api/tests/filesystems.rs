use super::*;
use crate::identity::{Region, ResourceId};
use StorageChange as C;
use alloc::{format, string::String};
use file::v1alpha1::api::*;

const F: &str = "33333333-3333-4333-8333-333333333333";
const S: &str = "44444444-4444-4444-8444-444444444444";
const R: &str = "55555555-5555-4555-8555-555555555555";
const ROOT: &str = "/file/v1alpha1/regions/fr-par";
const HERE: Locality = Locality::Regional(Region::FrPar);
const MIN: u64 = 25_000_000_000;
const MAX: u64 = 50_000_000_000_000;

fn id(value: &str) -> ResourceId<'_> {
    ok(ResourceId::new(value))
}

fn read() -> Case<'static> {
    Case {
        locality: HERE,
        account: project(),
        intent: Intent::default().sensitive(),
    }
}

fn review<O: Operation>(c: StorageChange<'_>) -> StorageReview<'_> {
    ok(StorageReview::new::<O>(
        ok(ProjectId::new(PROJECT)),
        HERE,
        c,
    ))
}

fn write<'a>(rv: &'a StorageReview<'a>) -> Case<'a> {
    Case {
        intent: read().intent.storage(rv),
        ..read()
    }
}

fn fs() -> String {
    format!(
        r#"{{"id":"{F}","region":"fr-par","project_id":"{PROJECT}","organization_id":"{ORG}","number_of_attachments":0,"size":{MIN},"status":"available","srn":"srn://file.scw.eu/regions/fr-par/file-systems/{F}"}}"#
    )
}

fn snapshot() -> String {
    format!(
        r#"{{"id":"{S}","region":"fr-par","project_id":"{PROJECT}","size":null,"status":"creating","parent_filesystem":{{"id":"{F}"}}}}"#
    )
}

#[test]
fn filesystems_and_catalog() -> Result<()> {
    let cx = read();
    let root = format!("{ROOT}/filesystems");
    let path = format!("{root}/{F}");
    let price = r#"{"currency_code":"EUR","units":0,"nanos":150}"#;
    let types = format!(
        r#"{{"filesystem_types":[{{"name":"standard","filesystem_price_gb_per_hour":{price}}}],"total_count":1}}"#
    );
    let list = ListFileSystemTypes::request()?;
    let type_path = format!("{ROOT}/filesystem-types");
    for bad in ["-1", "1000000000"] {
        cx.rejects_body(&list, &type_path, &types.replace("150", bad));
    }
    let _ = cx.exchange(list, Method::Get, &type_path, None, &types);
    let list = ListFileSystems::request()?.with(ListFileSystems::PROJECT_ID, PROJECT)?;
    let _ = cx.exchange(
        list,
        Method::Get,
        &format!("{root}?project_id={PROJECT}"),
        None,
        &format!(r#"{{"filesystems":[{}],"total_count":1}}"#, fs()),
    );
    let _ = cx.exchange(GetFileSystem::request(F)?, Method::Get, &path, None, &fs());
    let source = CreateFileSystemRequestFromEmpty::object(MIN)?;
    let _ = write(&review::<CreateFileSystem>(C::Empty(MIN))).exchange(
        CreateFileSystem::request("new", PROJECT)?.with(CreateFileSystem::FROM_EMPTY, &source)?,
        Method::Post,
        &root,
        Some(&format!(
            r#"{{"name":"new","project_id":"{PROJECT}","from_empty":{{"size":{MIN}}}}}"#
        )),
        &fs(),
    );
    let _ = write(&review::<UpdateFileSystem>(C::Resize(id(F), MIN, MAX))).exchange(
        UpdateFileSystem::request(F)?.with(UpdateFileSystem::SIZE, MAX)?,
        Method::Patch,
        &path,
        Some(&format!(r#"{{"size":{MAX}}}"#)),
        &fs().replace("25000000000", "50000000000000"),
    );
    let _ = write(&review::<DeleteFileSystem>(C::Delete(id(F), 0))).exchange(
        DeleteFileSystem::request(F)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn snapshots_with_nullable_size() -> Result<()> {
    let root = format!("{ROOT}/snapshots");
    let path = format!("{root}/{S}");
    let cx = read();
    let list = ListSnapshots::request()?
        .with(ListSnapshots::FILESYSTEM_ID, F)?
        .with(ListSnapshots::PROJECT_ID, PROJECT)?;
    let url = format!("{root}?filesystem_id={F}&project_id={PROJECT}");
    let page = format!(r#"{{"snapshots":[{}],"total_count":1}}"#, snapshot());
    cx.rejects_body(&list, &url, &page.replace(F, S));
    let _ = cx.exchange(list, Method::Get, &url, None, &page);
    let _ = cx.exchange(
        GetSnapshot::request(S)?,
        Method::Get,
        &path,
        None,
        &snapshot(),
    );
    let _ = write(&review::<CreateSnapshot>(C::Snapshot(id(F)))).exchange(
        CreateSnapshot::request(F, "new", PROJECT)?,
        Method::Post,
        &root,
        Some(&format!(
            r#"{{"filesystem_id":"{F}","name":"new","project_id":"{PROJECT}"}}"#
        )),
        &snapshot(),
    );
    let _ = write(&review::<UpdateSnapshot>(C::Update(id(S)))).exchange(
        UpdateSnapshot::request(S)?.with(UpdateSnapshot::NAME, "new")?,
        Method::Patch,
        &path,
        Some(r#"{"name":"new"}"#),
        &snapshot()
            .replace("null", "25000000000")
            .replace("creating", "available"),
    );
    let _ = write(&review::<DeleteSnapshot>(C::Delete(id(S), 0))).exchange(
        DeleteSnapshot::request(S)?,
        Method::Delete,
        &path,
        None,
        &snapshot().replace("creating", "deleting"),
    );
    Ok(())
}

#[test]
fn attachment_scope_cannot_widen() -> Result<()> {
    let cx = read();
    cx.rejects(&ListAttachments::request()?, ContractError::Missing);
    let req = || ListAttachments::request()?.with(ListAttachments::FILESYSTEM_ID, F);
    cx.rejects(
        &req()?.with(ListAttachments::ZONE, "nl-ams-1")?,
        ContractError::Scope,
    );
    cx.rejects(
        &req()?.with(ListAttachments::RESOURCE_TYPE, "unknown_resource_type")?,
        ContractError::Value,
    );
    let query = req()?
        .with(ListAttachments::RESOURCE_ID, R)?
        .with(ListAttachments::RESOURCE_TYPE, "instance_server")?
        .with(ListAttachments::ZONE, "fr-par-1")?;
    let url = format!(
        "{ROOT}/attachments?filesystem_id={F}&resource_id={R}&resource_type=instance_server&zone=fr-par-1"
    );
    let row = format!(
        r#"{{"id":"{S}","filesystem_id":"{F}","resource_id":"{R}","region":"fr-par","resource_type":"instance_server","zone":"fr-par-1"}}"#
    );
    let page = format!(r#"{{"attachments":[{row}],"total_count":1}}"#);
    for bad in [
        page.replace(R, F),
        page.replace(F, R),
        page.replace("fr-par-1", "fr-par-2"),
        page.replace("fr-par", "nl-ams"),
        page.replace("\"fr-par-1\"", "null"),
        page.replace("instance_server", "unknown_resource_type"),
    ] {
        cx.rejects_body(&query, &url, &bad);
    }
    let _ = cx.exchange(query, Method::Get, &url, None, &page);
    Ok(())
}

#[test]
fn explicit_parent_and_strict_growth() -> Result<()> {
    let cx = read();
    let make = || CreateFileSystem::request("copy", PROJECT);
    let parent = CreateFileSystemRequestFromSnapshot::object(S)?;
    let source = CreateFileSystemRequestFromEmpty::object(MIN)?;
    let copy = make()?.with(CreateFileSystem::FROM_SNAPSHOT, &parent)?;
    write(&review::<CreateFileSystem>(C::Restore {
        snapshot: id(F),
        original: MIN,
        resize: None,
    }))
    .rejects(&copy, ContractError::Intent);
    let restore = review::<CreateFileSystem>(C::Restore {
        snapshot: id(S),
        original: MIN,
        resize: None,
    });
    let _ = write(&restore).exchange(
        copy,
        Method::Post,
        &format!("{ROOT}/filesystems"),
        Some(&format!(
            r#"{{"name":"copy","project_id":"{PROJECT}","from_snapshot":{{"snapshot_id":"{S}"}}}}"#
        )),
        &fs(),
    );
    let approval = review::<CreateFileSystem>(C::Empty(MIN));
    write(&approval).rejects(
        &make()?
            .with(CreateFileSystem::SIZE, MIN)?
            .with(CreateFileSystem::FROM_EMPTY, &source)?,
        ContractError::Combination,
    );
    write(&approval).rejects(&make()?, ContractError::Combination);
    write(&approval.visibility(true)).rejects(
        &make()?.with(CreateFileSystem::FROM_EMPTY, &source)?,
        ContractError::Intent,
    );
    for bad in [
        0,
        24_000_000_000,
        25_000_000_001,
        50_001_000_000_000,
        u64::MAX,
    ] {
        let src = CreateFileSystemRequestFromEmpty::object(bad)?;
        write(&review::<CreateFileSystem>(C::Empty(bad))).rejects(
            &make()?.with(CreateFileSystem::FROM_EMPTY, &src)?,
            ContractError::Limit,
        );
    }
    for bad in [MIN, 24_000_000_000, 50_001_000_000_000] {
        write(&review::<UpdateFileSystem>(C::Resize(id(F), MIN, bad))).rejects(
            &UpdateFileSystem::request(F)?.with(UpdateFileSystem::SIZE, bad)?,
            ContractError::Limit,
        );
    }
    write(&review::<DeleteFileSystem>(C::Delete(id(F), 1)))
        .rejects(&DeleteFileSystem::request(F)?, ContractError::Intent);
    cx.rejects(&ListFileSystems::request()?, ContractError::Missing);
    assert_eq!(StorageState::classify("cloning"), StorageState::Pending);
    Ok(())
}

#[test]
fn organization_filter_needs_matching_evidence() -> Result<()> {
    let cx = Case {
        account: org(),
        ..read()
    };
    let query = ListFileSystems::request()?.with(ListFileSystems::ORGANIZATION_ID, ORG)?;
    let url = format!("{ROOT}/filesystems?organization_id={ORG}");
    let page = format!(r#"{{"filesystems":[{}],"total_count":1}}"#, fs());
    cx.rejects_body(&query, &url, &page.replace(ORG, S));
    cx.rejects_body(
        &query,
        &url,
        &page.replace(&format!(r#""organization_id":"{ORG}","#), ""),
    );
    let _ = cx.exchange(query, Method::Get, &url, None, &page);
    Ok(())
}
