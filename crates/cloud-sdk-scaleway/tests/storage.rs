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

#[test]
fn restrict_reads_to_one_principal_and_prefix() -> Result<(), Error> {
    use cloud_sdk_scaleway::storage::{
        Text,
        access::policy::{
            Condition, Key, Operator, Permission, Policy, Principal, Principals, Resource,
            Statement,
        },
    };
    let mut scratch = EndpointStorage::new();
    let client = bucket(&mut scratch)?;
    let policy = Policy {
        id: Some(Text::new("reports")?),
        statements: vec![Statement {
            sid: None,
            principals: Principals::Scw(vec![Principal::Application(Text::new(
                "22222222-2222-4222-8222-222222222222",
            )?)]),
            actions: vec![Permission::GetObject],
            resources: vec![Resource::Prefix(Text::new("reports")?)],
            conditions: vec![Condition {
                operator: Operator::Bool,
                key: Key::SecureTransport,
                values: vec![Text::new("true")?],
            }],
        }],
    };
    let request = client.put_bucket_policy(&policy)?;
    assert_eq!(request.action(), Action::PutBucketPolicy);
    assert_eq!(request.target(), "/?policy");
    assert_eq!(request.header("content-type"), Some("application/json"));
    let body = core::str::from_utf8(request.body()).map_err(|_| Error::Input)?;
    assert!(body.contains("example-bucket/reports/*"));
    Ok(())
}

#[test]
fn retain_one_version_without_a_bypass() -> Result<(), Error> {
    use cloud_sdk_scaleway::{
        storage::{
            access::{Mode, Retention, RetentionUpdate},
            object::Object,
        },
        wire::scalar::Timestamp,
    };
    let mut scratch = EndpointStorage::new();
    let observed = bucket(&mut scratch)?.with_object_lock();
    let version = Object::current("reports/final")?.at("fixture-v1")?;
    let request = observed.put_object_retention(
        version,
        RetentionUpdate {
            current: None,
            desired: Retention {
                mode: Mode::Governance,
                until: Timestamp::parse("2035-02-01T00:00:00Z")?,
            },
            bypass_governance: false,
        },
    )?;
    assert_eq!(
        request.target(),
        "/reports/final?retention&versionId=fixture-v1"
    );
    assert_eq!(request.header("x-amz-bypass-governance-retention"), None);
    Ok(())
}

/// Generic adapter example. Supply an independently validated credential,
/// a trusted UTC clock and an explicit budget. Do not follow redirects.
pub async fn inspect_public_status(
    client: Storage<'_>,
    executor: &(impl cloud_sdk::transport::AsyncAuthorizedRawHttpExecutor + Sync),
    credentials: &cloud_sdk_scaleway::signing::SigningCredentials<'_>,
    now: cloud_sdk::authentication::UnixTime,
    budget: cloud_sdk_scaleway::storage::Budget,
) -> Result<bool, Error> {
    use cloud_sdk_scaleway::storage::{Access, Intent, Scratch};
    let request = client.get_bucket_policy_status()?;
    let mut body = vec![0; request.response_capacity()];
    let mut headers = vec![0; cloud_sdk::transport::MAX_RESPONSE_HEADER_BYTES];
    let approved = request.approve(Action::GetBucketPolicyStatus, Intent::Read, budget)?;
    let reply = approved
        .execute_async(
            executor,
            Access::Signed(credentials, now),
            Scratch {
                body: &mut body,
                headers: &mut headers,
            },
        )
        .await?;
    Ok(reply.value.public)
}
