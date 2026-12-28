//! Public, network-free examples. These use only fixture IDs and synthetic values.
#![cfg(feature = "s3")]
#![forbid(unsafe_code)]

use cloud_sdk_scaleway::{
    endpoint::S3Address,
    identity::{BucketName, ProjectId, Region},
    storage::{Action, EndpointStorage, Error, ObjectKey, Storage},
};

const PROJECT: &str = "11111111-1111-4111-8111-111111111111";

#[test]
fn official_route() -> Result<(), Error> {
    let mut scratch = EndpointStorage::new();
    let client = Storage::new(
        ProjectId::new(PROJECT).map_err(|_| Error::Input)?,
        Region::NlAms,
        S3Address::Path(BucketName::new("example.bucket").map_err(|_| Error::Input)?),
        &mut scratch,
    )?;
    let key = ObjectKey::new("reports/April + May.csv")?;
    let target = client.route(Action::GetObject, Some(key))?;
    assert_eq!(client.endpoint().host(), "s3.nl-ams.scw.cloud");
    assert_eq!(
        target.as_str(),
        "/example.bucket/reports/April%20%2B%20May.csv"
    );
    Ok(())
}

fn bucket(scratch: &mut EndpointStorage) -> Result<Storage<'_>, Error> {
    Storage::new(
        ProjectId::new(PROJECT).map_err(|_| Error::Input)?,
        Region::FrPar,
        S3Address::VirtualHosted(BucketName::new("example-bucket").map_err(|_| Error::Input)?),
        scratch,
    )
}

#[test]
fn replace_bucket_tags() -> Result<(), Error> {
    use cloud_sdk_scaleway::storage::bucket::Tag;
    let mut scratch = EndpointStorage::new();
    let client = bucket(&mut scratch)?.with_expected_owner(PROJECT)?;
    let tags = [Tag::new("department", "R&D")?];
    let request = client.put_bucket_tagging(&tags)?;
    assert_eq!(request.action(), Action::PutBucketTagging);
    assert_eq!(request.header("x-amz-expected-bucket-owner"), Some(PROJECT));
    assert!(request.header("content-md5").is_some());
    assert!(
        core::str::from_utf8(request.body())
            .map_err(|_| Error::Input)?
            .contains("R&amp;D")
    );
    Ok(())
}

#[test]
fn guarded_upload_and_range() -> Result<(), Error> {
    use cloud_sdk_scaleway::storage::{
        Checksum,
        object::{Condition, ETag, Object, Range, Read, Upload},
    };
    let mut scratch = EndpointStorage::new();
    let client = bucket(&mut scratch)?;
    let object = Object::current("reports/data.bin")?;
    let put = client.put_object(
        object.key,
        b"abc",
        Upload {
            sha256: true,
            ..Default::default()
        },
    )?;
    assert_eq!(put.header("if-none-match"), Some("*"));
    assert_eq!(
        put.header("x-amz-checksum-sha256"),
        Some(Checksum::of(b"abc").base64()?.as_str())
    );
    let hash = Checksum::of(b"bc");
    let range = Read {
        condition: Some(Condition::Match(ETag::new("revision-1")?)),
        range: Some(Range { first: 1, last: 2 }),
        total: Some(3),
        expected: Some(&hash),
        ..Default::default()
    };
    let get = client.get_object(object, range, 2)?;
    assert_eq!(get.header("range"), Some("bytes=1-2"));
    Ok(())
}

#[test]
fn initiate_known_length_multipart() -> Result<(), Error> {
    use cloud_sdk_scaleway::storage::multipart::{Checksums, Initiate, Plan};
    let mut scratch = EndpointStorage::new();
    let client = bucket(&mut scratch)?;
    let plan = Plan::new(13_000_000, 6_000_000, Checksums::CompositeSha256)?;
    assert_eq!(plan.count(), 3);
    assert_eq!(plan.range(3)?.length()?, 1_000_000);
    let request = client.create_multipart_upload(
        ObjectKey::new("archive.bin")?,
        plan,
        Initiate::default(),
    )?;
    assert_eq!(request.target(), "/archive.bin?uploads");
    assert_eq!(request.header("x-amz-checksum-type"), Some("COMPOSITE"));
    Ok(())
}
