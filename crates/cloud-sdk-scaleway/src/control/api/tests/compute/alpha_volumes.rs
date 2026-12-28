use super::*;
use crate::identity::{BucketName, Region};
use ComputeEffect::*;
use volume::*;

const SIZE: u64 = 10_000_000_000;
const BUCKET: &str = "example-disk-backup";
const KEY: &str = "prefix/server.qcow2";

#[test]
fn local_disks_are_not_sbs_and_have_no_v1_volume_wrapper() -> Result<()> {
    let path = format!("{ALPHA}/volumes");
    let disk = format!(
        r#"{{{},"name":"root","volume_type":"l_ssd","size":{SIZE},"base_snapshot_id":"{OTHER}"}}"#,
        zonal()
    );
    let create = CreateVolume::request(PROJECT, "root", "l_ssd")?
        .with(CreateVolume::BASE_SNAPSHOT_ID, OTHER)?
        .with(CreateVolume::SIZE, SIZE)?;
    let _ = write(&review::<CreateVolume>(&[])).exchange(
        create, Method::Post, &path, Some(&format!(
            r#"{{"project_id":"{PROJECT}","name":"root","size":{SIZE},"base_snapshot_id":"{OTHER}","volume_type":"l_ssd"}}"#)), &disk);
    let path = format!("{path}/{ID}");
    let update = UpdateVolume::request(ID)?.with(UpdateVolume::SIZE, SIZE)?;
    let review_disk = review::<UpdateVolume>(&[ID]).disk_size(5_000_000_000);
    write(&review_disk).rejects(&update, ContractError::Intent);
    write(&review_disk.disk_size(20_000_000_000)).rejects(&update, ContractError::Combination);
    let _ = write(&review_disk.effects(&[Resize])).exchange(
        update,
        Method::Patch,
        &path,
        Some(&format!(r#"{{"size":{SIZE}}}"#)),
        &disk,
    );
    let delete = DeleteVolume::request(ID)?;
    write(&review::<DeleteVolume>(&[ID]).attachment(ID, Some(OTHER)))
        .rejects(&delete, ContractError::Intent);
    let _ = write(&review::<DeleteVolume>(&[ID]).attachment(ID, None)).exchange(
        delete,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn snapshot_creation_publication_and_deletion() -> Result<()> {
    let path = format!("{ALPHA}/snapshots");
    let snapshot = format!(
        r#"{{{},"name":"nightly","base_volume_id":"{OTHER}","size":{SIZE}}}"#,
        zonal()
    );
    let _ = write(&review::<CreateSnapshot>(&[])).exchange(
        CreateSnapshot::request(PROJECT,"nightly",OTHER,false)?, Method::Post, &path,
        Some(&format!(r#"{{"project_id":"{PROJECT}","name":"nightly","base_volume_id":"{OTHER}","public":false}}"#)), &snapshot);
    let path = format!("{path}/{ID}");
    let patch = UpdateSnapshot::request(ID)?.with(UpdateSnapshot::PUBLIC, true)?;
    let evidence = review::<UpdateSnapshot>(&[ID]);
    write(&evidence).rejects(&patch, ContractError::Intent);
    let _ = write(&evidence.effects(&[Publish])).exchange(
        patch,
        Method::Patch,
        &path,
        Some(r#"{"public":true}"#),
        &snapshot,
    );
    let _ = write(&review::<DeleteSnapshot>(&[ID])).exchange(
        DeleteSnapshot::request(ID)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn import_and_export_use_object_key_and_bound_same_region_bucket() -> Result<()> {
    let path = format!("{ALPHA}/snapshots");
    let snapshot = format!(
        r#"{{{},"name":"restored","volume_type":"l_ssd","size":{SIZE}}}"#,
        zonal()
    );
    let bucket = ok(BucketName::new(BUCKET));
    let entry = format!(r#""bucket":"{BUCKET}","object_key":"{KEY}""#);
    let source = review::<ImportSnapshotFromObjectStorage>(&[]).object(bucket, Region::FrPar, KEY);
    let _ = write(&source).exchange(
        ImportSnapshotFromObjectStorage::request(PROJECT, "restored", BUCKET, KEY, "l_ssd")?
            .with(ImportSnapshotFromObjectStorage::SIZE, SIZE)?,
        Method::Post, &format!("{path}/import-from-object-storage"), Some(&format!(
            r#"{{"project_id":"{PROJECT}","name":"restored",{entry},"size":{SIZE},"volume_type":"l_ssd"}}"#)), &snapshot);
    let export = ExportSnapshotToObjectStorage::request(ID, BUCKET, KEY)?;
    let review_export = review::<ExportSnapshotToObjectStorage>(&[ID]);
    write(&review_export.object(bucket, Region::NlAms, KEY)).rejects(&export, ContractError::Scope);
    write(&review_export.object(bucket, Region::FrPar, "other"))
        .rejects(&export, ContractError::Scope);
    let _ = write(&review_export.object(bucket, Region::FrPar, KEY)).exchange(
        export,
        Method::Post,
        &format!("{path}/{ID}/export-to-object-storage"),
        Some(&format!("{{{entry}}}")),
        &snapshot,
    );
    Ok(())
}
