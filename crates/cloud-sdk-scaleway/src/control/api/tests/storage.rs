use super::*;
mod bounds;
use crate::identity::{BucketName, Region, ResourceId, Zone};
use StorageChange as C;
use alloc::{format, string::String};
use block::v1::api::*;

const V: &str = "33333333-3333-4333-8333-333333333333";
const S: &str = "44444444-4444-4444-8444-444444444444";
const B: &str = "backups";
const KEY: &str = "folder/a.qcow2";
const GB: u64 = 1_000_000_000;
const HERE: Locality = Locality::Zonal(Zone::FrPar1);

fn id(s: &str) -> ResourceId<'_> {
    ok(ResourceId::new(s))
}

fn read() -> Case<'static> {
    Case {
        locality: HERE,
        account: project(),
        intent: Intent::default().sensitive(),
    }
}

fn review<O: Operation>(change: StorageChange<'_>) -> StorageReview<'_> {
    ok(StorageReview::new::<O>(
        ok(ProjectId::new(PROJECT)),
        HERE,
        change,
    ))
}

fn write<'a>(review: &'a StorageReview<'a>) -> Case<'a> {
    Case {
        intent: read().intent.storage(review),
        ..read()
    }
}

fn row(id: &str) -> String {
    format!(
        r#"{{"id":"{id}","project_id":"{PROJECT}","status":"available","size":1000000000,"zone":"fr-par-1"}}"#
    )
}

fn snapshot() -> String {
    format!(
        r#"{{"id":"{S}","project_id":"{PROJECT}","status":"creating","size":1000000000,"zone":"fr-par-1","parent_volume":{{"id":"{V}"}},"public":false}}"#
    )
}

fn import() -> C<'static> {
    C::Import(Region::FrPar, ok(BucketName::new(B)), KEY)
}
fn import_body() -> String {
    format!(r#"{{"bucket":"{B}","key":"{KEY}","name":"new","project_id":"{PROJECT}"}}"#)
}

macro_rules! check_version {
    ($version:ident,$root:literal,($($deleted:expr)?),$query:literal)=>{
        #[test]
        fn $version()->Result<()> {
            use block::$version::api::*;
            let cx=read();
            let root=$root;
            let v=format!("{root}/volumes");
            let s=format!("{root}/snapshots");
            let v_id=format!("{v}/{V}");
            let s_id=format!("{s}/{S}");
            let _=cx.exchange(ListVolumeTypes::request()?,Method::Get,&format!("{root}/volume-types"),None,
                r#"{"volume_types":[{"type":"sbs_5k","zone":"fr-par-1"}],"total_count":1}"#);
            let _=cx.exchange(ListVolumes::request($($deleted)?)?.with(ListVolumes::PROJECT_ID,PROJECT)?,Method::Get,
                &format!("{v}?project_id={PROJECT}{}",$query),None,
                &format!(r#"{{"volumes":[{}],"total_count":1}}"#,row(V)));
            let _=cx.exchange(GetVolume::request(V)?,Method::Get,&v_id,None,&row(V));
            let _=cx.exchange(ListSnapshots::request($($deleted)?)?.with(ListSnapshots::PROJECT_ID,PROJECT)?,Method::Get,
                &format!("{s}?project_id={PROJECT}{}",$query),None,
                &format!(r#"{{"snapshots":[{}],"total_count":1}}"#,row(S)));
            let _=cx.exchange(GetSnapshot::request(S)?,Method::Get,&s_id,None,&row(S));
            let empty=CreateVolumeRequestFromEmpty::object(GB)?;
            let create=CreateVolume::request("new",PROJECT)?.with(CreateVolume::PERF_IOPS,5000)?
                .with(CreateVolume::FROM_EMPTY,&empty)?;
            let _=write(&review::<CreateVolume>(C::Empty(GB))).exchange(
                create,Method::Post,&v,
                Some(&format!(r#"{{"name":"new","perf_iops":5000,"project_id":"{PROJECT}","from_empty":{{"size":1000000000}}}}"#)),&row(V));
            let _=write(&review::<UpdateVolume>(C::Resize(id(V),GB,2_000_000_000))).exchange(
                UpdateVolume::request(V)?.with(UpdateVolume::SIZE,2_000_000_000)?,Method::Patch,&v_id,
                Some(r#"{"size":2000000000}"#),&row(V).replace("1000000000","2000000000"));
            let _=write(&review::<CreateSnapshot>(C::Snapshot(id(V)))).exchange(
                CreateSnapshot::request(V,PROJECT)?,Method::Post,&s,
                Some(&format!(r#"{{"volume_id":"{V}","project_id":"{PROJECT}"}}"#)),&snapshot());
            let _=write(&review::<UpdateSnapshot>(C::Update(id(S)))).exchange(
                UpdateSnapshot::request(S)?.with(UpdateSnapshot::NAME,"new")?,Method::Patch,&s_id,
                Some(r#"{"name":"new"}"#),&row(S));
            let _=write(&review::<ImportSnapshotFromObjectStorage>(import())).exchange(
                ImportSnapshotFromObjectStorage::request(B,KEY,"new",PROJECT)?,Method::Post,
                &format!("{s}/import-from-object-storage"),Some(&import_body()),&row(S));
            let export=C::Export(id(S),Region::FrPar,ok(BucketName::new(B)),KEY);
            let _=write(&review::<ExportSnapshotToObjectStorage>(export)).exchange(
                ExportSnapshotToObjectStorage::request(S,B,KEY)?,Method::Post,&format!("{s_id}/export-to-object-storage"),
                Some(&format!(r#"{{"bucket":"{B}","key":"{KEY}"}}"#)),&row(S));
            let _=write(&review::<DeleteSnapshot>(C::Delete(id(S),0))).exchange(
                DeleteSnapshot::request(S)?,Method::Delete,&s_id,None,"");
            let _=write(&review::<DeleteVolume>(C::Delete(id(V),0))).exchange(
                DeleteVolume::request(V)?,Method::Delete,&v_id,None,"");
            Ok(())
        }
    };
}

check_version!(
    v1,
    "/block/v1/zones/fr-par-1",
    (false),
    "&include_deleted=false"
);
check_version!(v1alpha1, "/block/v1alpha1/zones/fr-par-1", (), "");

#[test]
fn legacy_import_needs_its_own_scope() -> Result<()> {
    use block::v1alpha1::api::ImportSnapshotFromS3;
    let request = ImportSnapshotFromS3::request(B, KEY, "new", PROJECT)?;
    write(&review::<ImportSnapshotFromObjectStorage>(import()))
        .rejects(&request, ContractError::Intent);
    let mut approval = review::<ImportSnapshotFromS3>(import());
    const OTHER: Locality = Locality::Zonal(Zone::FrPar2);
    let wrong =
        StorageReview::new::<ImportSnapshotFromS3>(ok(ProjectId::new(PROJECT)), OTHER, import())?;
    write(&wrong).rejects(&request, ContractError::Intent);
    let _ = write(&approval).exchange(
        request,
        Method::Post,
        "/block/v1alpha1/zones/fr-par-1/snapshots/import-from-s3",
        Some(&import_body()),
        &row(S),
    );
    approval =
        review::<ImportSnapshotFromS3>(C::Import(Region::NlAms, ok(BucketName::new(B)), KEY));
    write(&approval).rejects(
        &ImportSnapshotFromS3::request(B, KEY, "new", PROJECT)?,
        ContractError::Scope,
    );
    Ok(())
}
