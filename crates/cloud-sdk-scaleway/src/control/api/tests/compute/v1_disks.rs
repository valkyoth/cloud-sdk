use super::*;
use crate::identity::{BucketName, Region};
use ComputeEffect::*;
use v1::*;

const SIZE: u64 = 10_000_000_000;
const BUCKET: &str = "private-archive";
const KEY: &str = "exports/disk.qcow2";

fn destination<O: Operation>(paths: &'static [&'static str]) -> ComputeIntent<'static> {
    review::<O>(paths).object(ok(BucketName::new(BUCKET)), Region::FrPar, KEY)
}

#[test]
fn volume_from_size_or_snapshot_and_grow_only_replacements() -> Result<()> {
    let path = format!("{INSTANCE}/volumes");
    let volume = format!(
        r#"{{"volume":{{{},"size":{SIZE},"volume_type":"l_ssd"}}}}"#,
        owned()
    );
    let create = review::<CreateVolume>(&[]);
    let blank = || CreateVolume::request("data", "l_ssd")?.with(CreateVolume::PROJECT, PROJECT);
    write(&create).created(
        blank()?.with(CreateVolume::SIZE, SIZE)?,
        &path,
        &format!(r#"{{"name":"data","project":"{PROJECT}","volume_type":"l_ssd","size":{SIZE}}}"#),
        &volume,
    )?;
    write(&create).created(blank()?.with(CreateVolume::BASE_SNAPSHOT,OTHER)?,&path,&format!(
        r#"{{"name":"data","project":"{PROJECT}","volume_type":"l_ssd","base_snapshot":"{OTHER}"}}"#),&volume)?;
    write(&create).rejects(&blank()?, ContractError::Combination);
    write(&create).rejects(
        &blank()?.with(CreateVolume::SIZE, 513)?,
        ContractError::Value,
    );
    write(&create).rejects(
        &blank()?
            .with(CreateVolume::SIZE, SIZE)?
            .with(CreateVolume::BASE_SNAPSHOT, OTHER)?,
        ContractError::Combination,
    );
    let path = format!("{path}/{ID}");
    let update = review::<UpdateVolume>(&[ID]).disk_size(5_000_000_000);
    let patch = UpdateVolume::request(ID)?.with(UpdateVolume::SIZE, SIZE)?;
    write(&update).rejects(&patch, ContractError::Intent);
    write(&update.disk_size(20_000_000_000)).rejects(&patch, ContractError::Combination);
    let _ = write(&update.effects(&[Resize])).exchange(
        patch,
        Method::Patch,
        &path,
        Some(r#"{"size":10000000000}"#),
        &volume,
    );
    let _ = write(
        &review::<SetVolume>(&[ID])
            .disk_size(SIZE)
            .effects(&[Replace]),
    )
    .exchange(
        SetVolume::request(ID, "data", SIZE, "l_ssd", "available")?,
        Method::Put,
        &path,
        Some(r#"{"name":"data","size":10000000000,"volume_type":"l_ssd","state":"available"}"#),
        &volume,
    );
    let remove = review::<DeleteVolume>(&[ID]);
    write(&remove.attachment(ID, Some(OTHER)))
        .rejects(&DeleteVolume::request(ID)?, ContractError::Intent);
    let _ = write(&remove.attachment(ID, None)).exchange(
        DeleteVolume::request(ID)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn snapshot_import_source_and_export_destination_are_not_implicit() -> Result<()> {
    let path = format!("{INSTANCE}/snapshots");
    let snapshot = format!(r#"{{"snapshot":{{{},"size":{SIZE}}}}}"#, owned());
    let source = || CreateSnapshot::request("base")?.with(CreateSnapshot::PROJECT, PROJECT);
    write(&review::<CreateSnapshot>(&[])).created(
        source()?.with(CreateSnapshot::VOLUME_ID, OTHER)?,
        &path,
        &format!(r#"{{"name":"base","volume_id":"{OTHER}","project":"{PROJECT}"}}"#),
        &snapshot,
    )?;
    let import = source()?
        .with(CreateSnapshot::BUCKET, BUCKET)?
        .with(CreateSnapshot::KEY, KEY)?
        .with(CreateSnapshot::SIZE, SIZE)?;
    write(&review::<CreateSnapshot>(&[])).rejects(&import, ContractError::Intent);
    write(&destination::<CreateSnapshot>(&[])).created(import,&path,&format!(
        r#"{{"name":"base","project":"{PROJECT}","bucket":"{BUCKET}","key":"{KEY}","size":{SIZE}}}"#),&snapshot)?;
    write(&destination::<CreateSnapshot>(&[])).rejects(
        &source()?
            .with(CreateSnapshot::VOLUME_ID, OTHER)?
            .with(CreateSnapshot::KEY, KEY)?,
        ContractError::Combination,
    );
    let path = format!("{path}/{ID}");
    let _ = write(&review::<UpdateSnapshot>(&[ID])).exchange(
        UpdateSnapshot::request(ID)?.with(UpdateSnapshot::NAME, "new")?,
        Method::Patch,
        &path,
        Some(r#"{"name":"new"}"#),
        &snapshot,
    );
    let _=write(&review::<SetSnapshot>(&[ID]).disk_size(SIZE).effects(&[Replace])).exchange(
        SetSnapshot::request(ID,ID,"base","l_ssd",SIZE,"available")?,Method::Put,&path,Some(&format!(
        r#"{{"id":"{ID}","name":"base","volume_type":"l_ssd","size":{SIZE},"state":"available"}}"#)),&snapshot);
    let export = ExportSnapshot::request(ID, BUCKET, KEY)?;
    write(&review::<ExportSnapshot>(&[ID]).object(ok(BucketName::new(BUCKET)), Region::NlAms, KEY))
        .rejects(&export, ContractError::Scope);
    let _ = write(&destination::<ExportSnapshot>(&[ID])).exchange(
        export,
        Method::Post,
        &format!("{path}/export"),
        Some(&format!(r#"{{"bucket":"{BUCKET}","key":"{KEY}"}}"#)),
        &format!(r#"{{"task":{{"id":"{OTHER}","status":"pending","zone":"fr-par-1"}}}}"#),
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
fn image_visibility_and_full_replacement_are_independent() -> Result<()> {
    let path = format!("{INSTANCE}/images");
    let private = format!(r#"{{"image":{{{},"public":false}}}}"#, owned());
    let public = format!(r#"{{"image":{{{},"public":true}}}}"#, owned());
    write(&review::<CreateImage>(&[])).created(
        CreateImage::request("base", OTHER, "x86_64")?.with(CreateImage::PROJECT, PROJECT)?,
        &path,
        &format!(
            r#"{{"name":"base","root_volume":"{OTHER}","arch":"x86_64","project":"{PROJECT}"}}"#
        ),
        &private,
    )?;
    let path = format!("{path}/{ID}");
    let publish = UpdateImage::request(ID)?.with(UpdateImage::PUBLIC, true)?;
    let update = review::<UpdateImage>(&[ID]);
    write(&update).rejects(&publish, ContractError::Intent);
    let _ = write(&update.effects(&[Publish])).exchange(
        publish,
        Method::Patch,
        &path,
        Some(r#"{"public":true}"#),
        &public,
    );
    write(&update.effects(&[Publish])).malformed(
        UpdateImage::request(ID)?.with(UpdateImage::PUBLIC, true)?,
        Method::Patch,
        &path,
        r#"{"public":true}"#,
        &private,
    )?;
    let disk = VolumeSummaryInput::object()?.with(VolumeSummaryInput::ID, OTHER)?;
    let _=write(&review::<SetImage>(&[ID]).effects(&[Replace])).exchange(
        SetImage::request(ID,"base","x86_64",PROJECT,false,&disk)?,Method::Put,&path,Some(&format!(
        r#"{{"name":"base","arch":"x86_64","from_server":"{PROJECT}","public":false,"root_volume":{{"id":"{OTHER}"}}}}"#)),&private);
    let _ = write(&review::<DeleteImage>(&[ID])).exchange(
        DeleteImage::request(ID)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn block_migration_requires_matching_plan_and_independent_legacy_authority() -> Result<()> {
    let path = format!("{INSTANCE}/block-migration");
    let _ = write(&review::<CheckBlockMigrationOrganizationQuotas>(&[])).exchange(
        CheckBlockMigrationOrganizationQuotas::request(ORG)?,
        Method::Post,
        &format!("{path}/check-organization-quotas"),
        Some(&format!(r#"{{"organization":"{ORG}"}}"#)),
        "",
    );
    let plan = review::<PlanBlockMigration>(&[]).effects(&[LegacyMigration]);
    let request = PlanBlockMigration::request()?.with(PlanBlockMigration::VOLUME_ID, ID)?;
    write(&plan).rejects(&request, ContractError::Intent);
    let cx = Case {
        intent: Intent::default().experimental().sensitive().compute(&plan),
        ..case()
    };
    cx.rejects(&PlanBlockMigration::request()?, ContractError::Combination);
    let reply = format!(
        r#"{{"volume":{{{},"size":{SIZE}}},"snapshots":[],"validation_key":"fixture-reference"}}"#,
        owned()
    );
    let checked = cx.exchange(
        request,
        Method::Post,
        &format!("{path}/plan"),
        Some(&format!(r#"{{"volume_id":"{ID}"}}"#)),
        &reply,
    );
    let apply = review::<ApplyBlockMigration>(&[])
        .effects(&[LegacyMigration])
        .migration(&checked);
    let cx = Case {
        intent: Intent::default().experimental().sensitive().compute(&apply),
        ..case()
    };
    cx.rejects(
        &ApplyBlockMigration::request("other")?.with(ApplyBlockMigration::VOLUME_ID, ID)?,
        ContractError::Intent,
    );
    cx.rejects(
        &ApplyBlockMigration::request("fixture-reference")?
            .with(ApplyBlockMigration::VOLUME_ID, OTHER)?,
        ContractError::Scope,
    );
    let _ = cx.exchange(
        ApplyBlockMigration::request("fixture-reference")?
            .with(ApplyBlockMigration::VOLUME_ID, ID)?,
        Method::Post,
        &format!("{path}/apply"),
        Some(&format!(
            r#"{{"volume_id":"{ID}","validation_key":"fixture-reference"}}"#
        )),
        "",
    );
    Ok(())
}
