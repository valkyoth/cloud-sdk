use super::*;

#[test]
fn deletion_exposure_and_growth_have_independent_preconditions() -> Result<()> {
    let delete = DeleteVolume::request(V)?;
    read().rejects(&delete, ContractError::Intent);
    for change in [C::Delete(id(V), 1), C::Delete(id(S), 0), C::Update(id(V))] {
        write(&review::<DeleteVolume>(change)).rejects(&delete, ContractError::Intent);
    }
    let create = CreateSnapshot::request(V, PROJECT)?.with(CreateSnapshot::PUBLIC, true)?;
    let snapshot_review = review::<CreateSnapshot>(C::Snapshot(id(V)));
    write(&snapshot_review).rejects(&create, ContractError::Intent);
    write(&snapshot_review.visibility(false)).rejects(&create, ContractError::Intent);
    let _ = write(&snapshot_review.visibility(true)).exchange(
        create,
        Method::Post,
        "/block/v1/zones/fr-par-1/snapshots",
        Some(&format!(
            r#"{{"volume_id":"{V}","project_id":"{PROJECT}","public":true}}"#
        )),
        &snapshot().replace("false", "true"),
    );
    for (old, new) in [
        (GB, 0),
        (2_000_000_000, GB),
        (GB, 1_000_000_001),
        (GB, u64::MAX),
        (GB, 10_001_000_000_000),
    ] {
        write(&review::<UpdateVolume>(C::Resize(id(V), old, new))).rejects(
            &UpdateVolume::request(V)?.with(UpdateVolume::SIZE, new)?,
            ContractError::Limit,
        );
    }
    let rev = review::<UpdateVolume>(C::Update(id(V)));
    write(&rev).rejects(&UpdateVolume::request(V)?, ContractError::Missing);
    write(&rev).rejects(
        &UpdateVolume::request(V)?.with(UpdateVolume::PERF_IOPS, 4999)?,
        ContractError::Value,
    );
    write(&rev).rejects(
        &UpdateVolume::request(V)?.with(UpdateVolume::SIZE, GB)?,
        ContractError::Intent,
    );
    Ok(())
}

#[test]
fn clone_binds_the_snapshot_and_original_capacity() -> Result<()> {
    let input = CreateVolumeRequestFromSnapshot::object()?
        .with(CreateVolumeRequestFromSnapshot::SNAPSHOT_ID, S)?;
    let request = CreateVolume::request("copy", PROJECT)?
        .with(CreateVolume::PERF_IOPS, 15000)?
        .with(CreateVolume::FROM_SNAPSHOT, &input)?;
    for (snapshot, resize) in [(id(V), None), (id(S), Some(GB))] {
        write(&review::<CreateVolume>(C::Restore {
            snapshot,
            original: GB,
            resize,
        }))
        .rejects(&request, ContractError::Intent);
    }
    let _=write(&review::<CreateVolume>(C::Restore{snapshot:id(S),original:GB,resize:None})).exchange(
        request,Method::Post,"/block/v1/zones/fr-par-1/volumes",
        Some(&format!(r#"{{"name":"copy","perf_iops":15000,"project_id":"{PROJECT}","from_snapshot":{{"snapshot_id":"{S}"}}}}"#)),
        &format!(r#"{{"id":"{V}","project_id":"{PROJECT}","status":"creating","size":1000000000,"zone":"fr-par-1","parent_snapshot_id":"{S}"}}"#));
    let change = review::<CreateVolume>(C::Empty(GB));
    let empty = CreateVolumeRequestFromEmpty::object(GB)?;
    let both = CreateVolume::request("conflict", PROJECT)?
        .with(CreateVolume::PERF_IOPS, 5000)?
        .with(CreateVolume::FROM_SNAPSHOT, &input)?
        .with(CreateVolume::FROM_EMPTY, &empty)?;
    write(&change).rejects(&both, ContractError::Combination);
    Ok(())
}

#[test]
fn exact_object_names_and_size_limits() -> Result<()> {
    let req = ImportSnapshotFromObjectStorage::request(B, KEY, "new", PROJECT)?;
    for change in [
        C::Import(Region::FrPar, ok(BucketName::new(B)), "other"),
        C::Import(Region::FrPar, ok(BucketName::new("other")), KEY),
        C::Import(Region::NlAms, ok(BucketName::new(B)), KEY),
    ] {
        write(&review::<ImportSnapshotFromObjectStorage>(change))
            .rejects(&req, ContractError::Scope);
    }
    let approval = review::<ImportSnapshotFromObjectStorage>(import());
    write(&approval).rejects(
        &req.with(ImportSnapshotFromObjectStorage::SIZE, 1_001_000_000_000)?,
        ContractError::Limit,
    );
    let export = ExportSnapshotToObjectStorage::request(S, B, KEY)?;
    let review = review::<ExportSnapshotToObjectStorage>(C::Export(
        id(V),
        Region::FrPar,
        ok(BucketName::new(B)),
        KEY,
    ));
    write(&review).rejects(&export, ContractError::Intent);
    Ok(())
}

#[test]
fn alpha_type_metadata_may_omit_but_never_contradict_its_zone() -> Result<()> {
    use block::v1alpha1::api::ListVolumeTypes as Alpha;
    let cx = Case {
        locality: HERE,
        account: AccountScope::Unscoped,
        ..Case::default()
    };
    let alpha = "/block/v1alpha1/zones/fr-par-1/volume-types";
    let stable = "/block/v1/zones/fr-par-1/volume-types";
    let page = r#"{"volume_types":[{"type":"sbs_5k","specs":{"perf_iops":5000,"class":"sbs"}}],"total_count":1}"#;
    let result = cx.exchange(Alpha::request()?, Method::Get, alpha, None, page);
    assert_eq!(result.page().and_then(Page::total), Some(1));
    cx.rejects_body(&ListVolumeTypes::request()?, stable, page);
    for zone in [r#""nl-ams-1""#, r#""""#, "null", "false"] {
        let body = page.replace(r#""specs""#, &format!(r#""zone":{zone},"specs""#));
        cx.rejects_body(&Alpha::request()?, alpha, &body);
        cx.rejects_body(&ListVolumeTypes::request()?, stable, &body);
    }
    cx.rejects_body(&Alpha::request()?, alpha, &page.replace("sbs_5k", ""));
    Ok(())
}

#[test]
fn filters_locality_and_transitions_are_checked() -> Result<()> {
    let path = format!("/block/v1/zones/fr-par-1/volumes/{V}");
    let request = GetVolume::request(V)?;
    for body in [
        row(S),
        row(V).replace(PROJECT, S),
        row(V).replace("fr-par-1", "nl-ams-1"),
        row(V).replace("1000000000", "0"),
        row(V).replace("1000000000", "18446744073709551616"),
        row(V).replace("1000000000", "1000000001"),
        row(V).replace("1000000000", r#"1000000000,"references":[{}]"#),
        row(V).replace(
            "1000000000",
            &format!(r#"1000000000,"srn":"srn://block.scw.eu/zones/fr-par-1/volumes/{S}""#),
        ),
    ] {
        read().rejects_body(&request, &path, &body);
    }
    let matching = row(V).replace(
        "1000000000",
        &format!(r#"1000000000,"srn":"srn://block.scw.eu/zones/fr-par-1/volumes/{V}""#),
    );
    read().rejects_body(
        &request,
        &path,
        &matching.replace("/volumes/", "/snapshots/"),
    );
    let _ = read().exchange(request, Method::Get, &path, None, &matching);
    let query = ListVolumes::request(false)?.with(ListVolumes::PROJECT_ID, PROJECT)?;
    let path =
        format!("/block/v1/zones/fr-par-1/volumes?project_id={PROJECT}&include_deleted=false");
    read().rejects_body(
        &query,
        &path,
        &format!(r#"{{"volumes":[{},{}],"total_count":2}}"#, row(V), row(V)),
    );
    read().rejects_body(
        &query,
        &path,
        &format!(
            r#"{{"volumes":[{}],"total_count":1}}"#,
            row(V).replace("available", "deleted")
        ),
    );
    read().rejects(&ListVolumes::request(false)?, ContractError::Missing);
    assert_eq!(StorageState::classify("available"), StorageState::Available);
    assert_eq!(
        StorageState::classify("snapshotting"),
        StorageState::Pending
    );
    assert_eq!(StorageState::classify("error"), StorageState::Error);
    assert_eq!(StorageState::classify("deleted"), StorageState::Deleted);
    assert_eq!(
        StorageState::classify("future"),
        StorageState::Indeterminate
    );
    Ok(())
}

#[test]
fn growth_at_the_documented_limit_and_larger_observations() -> Result<()> {
    const LIMIT: u64 = 10_000_000_000_000;
    let path = format!("/block/v1/zones/fr-par-1/volumes/{V}");
    let _ = write(&review::<UpdateVolume>(C::Resize(id(V), GB, LIMIT))).exchange(
        UpdateVolume::request(V)?.with(UpdateVolume::SIZE, LIMIT)?,
        Method::Patch,
        &path,
        Some(r#"{"size":10000000000000}"#),
        &row(V).replace("1000000000", "10000000000000"),
    );
    let _ = read().exchange(
        GetVolume::request(V)?,
        Method::Get,
        &path,
        None,
        &row(V).replace("1000000000", "15000000000000"),
    );
    Ok(())
}

#[test]
fn filtered_references_must_really_match_the_requested_attachment() -> Result<()> {
    let query = ListVolumes::request(false)?
        .with(ListVolumes::PROJECT_ID, PROJECT)?
        .with(ListVolumes::PRODUCT_RESOURCE_ID, S)?;
    let path = format!(
        "/block/v1/zones/fr-par-1/volumes?project_id={PROJECT}&product_resource_id={S}&include_deleted=false"
    );
    let v = row(V).replace("1000000000",
        &format!(r#"1000000000,"references":[{{"id":"{V}","product_resource_id":"{S}","product_resource_type":"server"}}]"#));
    let body = format!(r#"{{"volumes":[{v}],"total_count":1}}"#);
    read().rejects_body(&query, &path, &body.replace(S, V));
    let _ = read().exchange(query, Method::Get, &path, None, &body);
    Ok(())
}
