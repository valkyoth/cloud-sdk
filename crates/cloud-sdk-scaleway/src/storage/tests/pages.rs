use super::*;
use object::*;

#[test]
fn v1_listing_and_resume() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let q = || c.list_objects(Listing::default(), Page::V1 { marker: None });
    let body=b"<ListBucketResult><Name>fixture-bucket</Name><Prefix/><Marker/><MaxKeys>1000</MaxKeys><IsTruncated>true</IsTruncated>
        <Contents><Key>item</Key><LastModified>2020-03-25T11:27:33.000Z</LastModified><ETag>v</ETag><Size>1</Size>
        <Owner><ID/><DisplayName/></Owner><StorageClass>STANDARD</StorageClass></Contents></ListBucketResult>";
    let p = ok(exchange(
        q,
        Action::ListObjects,
        Intent::Read,
        200,
        XML,
        body,
    ))
    .value;
    assert!(matches!(p.next,Some(Resume::Marker(t)) if t.as_str()=="item"));
}

#[test]
fn v2_prefix_cursor_and_count() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let filter = Listing {
        max: Some(2),
        prefix: Some("docs/"),
        delimiter: Some("/"),
    };
    let page = Page::V2 {
        token: Some("a+b"),
        start_after: None,
        fetch_owner: false,
    };
    let q = || c.list_objects(filter, page);
    assert_eq!(
        ok(q()).target(),
        "/?list-type=2&max-keys=2&prefix=docs%2F&delimiter=%2F&continuation-token=a%2Bb"
    );
    let wire="<ListBucketResult><Name>fixture-bucket</Name><Prefix>docs/</Prefix><Delimiter>/</Delimiter>
        <MaxKeys>2</MaxKeys><KeyCount>1</KeyCount><IsTruncated>true</IsTruncated>
        <ContinuationToken>a+b</ContinuationToken><NextContinuationToken>next</NextContinuationToken>
        <CommonPrefixes><Prefix>docs/xy/</Prefix></CommonPrefixes></ListBucketResult>";
    let list = |wire: &str| {
        exchange(
            q,
            Action::ListObjectsV2,
            Intent::Read,
            200,
            XML,
            wire.as_bytes(),
        )
    };
    assert!(
        matches!(ok(list(wire)).value.next,Some(Resume::Continuation(t)) if t.as_str()=="next")
    );
    for (from, to) in [
        ("fixture-bucket", "wrong"),
        ("next", "a+b"),
        ("true", "false"),
        ("docs/xy", "x"),
        ("KeyCount>1", "KeyCount>2"),
    ] {
        assert!(list(&wire.replace(from, to)).is_err());
    }
    assert!(
        c.list_objects(
            filter,
            Page::V2 {
                token: Some("token"),
                start_after: Some("key"),
                fetch_owner: false
            }
        )
        .is_err()
    );
}

#[test]
fn version_listing_checks_and_delete_markers() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let page = Page::Versions {
        key: None,
        version: None,
    };
    let q = || c.list_objects(Listing::default(), page);
    assert_eq!(ok(q()).target(), "/?versions");
    let wire="<ListVersionsResult><Name>fixture-bucket</Name><Prefix/><MaxKeys>1000</MaxKeys><IsTruncated>false</IsTruncated>
       <KeyMarker/><VersionIdMarker/><DeleteMarker><Key>item</Key><VersionId>v2</VersionId><IsLatest>true</IsLatest>
       <LastModified>2020-03-26T11:27:33.000Z</LastModified></DeleteMarker>
       <Version><Key>item</Key><VersionId>v1</VersionId><IsLatest>false</IsLatest>
       <LastModified>2020-03-25T11:27:33.000Z</LastModified><ETag>v</ETag><Size>1</Size>
       <StorageClass>STANDARD</StorageClass></Version></ListVersionsResult>";
    let list = |wire: &str| {
        exchange(
            q,
            Action::ListObjectVersions,
            Intent::Read,
            200,
            XML,
            wire.as_bytes(),
        )
    };
    let p = ok(list(wire)).value;
    assert_eq!(p.entries.len(), 2);
    assert!(p.entries.first().is_some_and(|e| e.deleted));
    assert!(list(&wire.replace("v1", "v2")).is_err());
    assert!(list(&wire.replace("Latest>false", "Latest>true")).is_err());
    assert!(
        c.list_objects(
            Listing::default(),
            Page::Versions {
                key: None,
                version: Some(ok(Version::new("v1")))
            }
        )
        .is_err()
    );
}

#[test]
fn share_restricts_authority_duration_and_method() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let creds = credentials(c);
    let id = ok(Object::current("test file"));
    let approve = || {
        ok(ok(c.put_object(
            id.key,
            b"abc",
            Upload {
                sha256: true,
                ..Default::default()
            },
        ))
        .approve(Action::PutObject, Intent::Write, budget()))
    };
    ok(
        approve().with_presigned(producer::access(&creds), 60, |url, headers| {
            assert!(url.starts_with("https://fixture-bucket.s3.fr-par.scw.cloud/test%20file?"));
            assert!(url.contains("X-Amz-Expires=60"));
            assert!(headers.iter().any(|h| h.name() == "x-amz-checksum-sha256"
                && h.value() == "ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0="));
        }),
    );
    assert_eq!(
        approve().with_presigned(producer::access(&creds), 61, |_, _| ()),
        Err(Error::Consent)
    );
    let delete = ok(ok(c.delete_object(id, Delete::default())).approve_observed(
        Action::DeleteObject,
        Intent::Destroy,
        budget(),
        RemoteState::Satisfied,
    ));
    assert_eq!(
        delete.with_presigned(producer::access(&creds), 60, |_, _| ()),
        Err(Error::Unsupported)
    );
}

pub(super) fn exercise() {
    v1_listing_and_resume();
    v2_prefix_cursor_and_count();
    version_listing_checks_and_delete_markers();
}
