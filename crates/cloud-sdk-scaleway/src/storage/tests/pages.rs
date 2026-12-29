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
fn v1_resume_cannot_revisit_an_already_listed_key_or_group() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let filter = Listing {
        delimiter: Some("/"),
        ..Default::default()
    };
    let page = Page::V1 { marker: Some("a") };
    let list = |marker: &str| {
        let wire = alloc::format!(
            "<ListBucketResult><Name>fixture-bucket</Name><Marker>a</Marker><Delimiter>/</Delimiter>
            <MaxKeys>1000</MaxKeys><IsTruncated>true</IsTruncated><NextMarker>{marker}</NextMarker>
            <Contents><Key>c</Key><LastModified>2020-03-25T11:27:33Z</LastModified>
            <ETag>v</ETag><Size>1</Size></Contents>
            <CommonPrefixes><Prefix>d/</Prefix></CommonPrefixes></ListBucketResult>"
        );
        exchange(
            || c.list_objects(filter, page),
            Action::ListObjects,
            Intent::Read,
            200,
            XML,
            wire.as_bytes(),
        )
    };
    assert!(matches!(ok(list("d/")).value.next, Some(Resume::Marker(k)) if k.as_str() == "d/"));
    for behind in ["b", "c"] {
        assert_eq!(list(behind).err(), Some(Error::Response));
    }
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
fn marker_and_start_after_exclude_previous_keys_and_groups() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let filter = Listing {
        delimiter: Some("/"),
        ..Default::default()
    };
    for (action, page, echo) in [
        (
            Action::ListObjects,
            Page::V1 {
                marker: Some("beta"),
            },
            "<Marker>beta</Marker>",
        ),
        (
            Action::ListObjectsV2,
            Page::V2 {
                token: None,
                start_after: Some("beta"),
                fetch_owner: false,
            },
            "<StartAfter>beta</StartAfter><KeyCount>2</KeyCount>",
        ),
    ] {
        let list = |key: &str, group: &str| {
            let wire = alloc::format!(
                "<ListBucketResult><Name>fixture-bucket</Name>{echo}<Delimiter>/</Delimiter>
                <MaxKeys>1000</MaxKeys><IsTruncated>false</IsTruncated>
                <Contents><Key>{key}</Key><LastModified>2020-03-25T11:27:33Z</LastModified>
                <ETag>v</ETag><Size>1</Size></Contents>
                <CommonPrefixes><Prefix>{group}</Prefix></CommonPrefixes></ListBucketResult>"
            );
            exchange(
                || c.list_objects(filter, page),
                action,
                Intent::Read,
                200,
                XML,
                wire.as_bytes(),
            )
        };
        ok(list("beta-1", "beta/"));
        assert_eq!(list("beta", "beta/").err(), Some(Error::Response));
        assert_eq!(list("alpha", "beta/").err(), Some(Error::Response));
        assert_eq!(list("beta-1", "alpha/").err(), Some(Error::Response));
    }
}

#[test]
fn version_pages_advance_by_key_without_ordering_version_ids() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let page = Page::Versions {
        key: Some("item"),
        version: Some(ok(Version::new("z"))),
    };
    let wire = "<ListVersionsResult><Name>fixture-bucket</Name><MaxKeys>1000</MaxKeys>
        <KeyMarker>item</KeyMarker><VersionIdMarker>z</VersionIdMarker>
        <IsTruncated>true</IsTruncated><NextKeyMarker>item</NextKeyMarker>
        <NextVersionIdMarker>a</NextVersionIdMarker>
        <DeleteMarker><Key>item</Key><VersionId>a</VersionId><IsLatest>false</IsLatest>
        <LastModified>2020-03-26T11:27:33Z</LastModified></DeleteMarker></ListVersionsResult>";
    let list = |wire: &str| {
        exchange(
            || c.list_objects(Listing::default(), page),
            Action::ListObjectVersions,
            Intent::Read,
            200,
            XML,
            wire.as_bytes(),
        )
    };
    assert!(matches!(
        ok(list(wire)).value.next,
        Some(Resume::Versions { key, version: Some(v) }) if key.as_str() == "item" && v.as_str() == "a"
    ));
    assert_eq!(
        list(&wire.replace("<NextKeyMarker>item", "<NextKeyMarker>earlier")).err(),
        Some(Error::Response)
    );
    assert_eq!(
        list(&wire.replace("<Key>item", "<Key>later")).err(),
        Some(Error::Response)
    );
    assert_eq!(
        list(&wire.replace("<VersionId>a", "<VersionId>z")).err(),
        Some(Error::Response)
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
