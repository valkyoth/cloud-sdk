use super::*;
use crate::storage::bucket::{CorsMethod, Tag};
use object::*;

const ABC: &str = "ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=";
const WRITTEN: &[(&str, &str)] = &[("etag", "\"abc\""), ("x-amz-checksum-sha256", ABC)];

#[test]
fn sha256_vectors() {
    for (bytes, expected) in [
        (&b"abc"[..], ABC),
        (&b""[..], "47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU="),
    ] {
        let c = Checksum::of(bytes);
        assert_eq!(ok(c.base64()).as_str(), expected);
        assert_eq!(ok(Checksum::from_base64(expected)), c);
    }
    for bad in [
        "",
        "abc",
        "ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0-",
        "ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=-2",
    ] {
        assert!(Checksum::from_base64(bad).is_err());
    }
}

#[test]
fn download_version_range_metadata_and_digest() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let id = ok(ok(Object::current("dir/a+ b")).at("x/y+="));
    let checksum = Checksum::of(b"abc");
    let read = Read {
        range: Some(Range { first: 3, last: 5 }),
        total: Some(7),
        condition: Some(Condition::Match(ok(ETag::new("\"v1\"")))),
        expected: Some(&checksum),
        media: &["text/plain"],
        metadata: &["x-amz-meta-name"],
        checksum_mode: false,
    };
    let q = || c.get_object(id, read, 4);
    let request = ok(q());
    assert_eq!(request.target(), "/dir/a%2B%20b?versionId=x%2Fy%2B%3D");
    assert_eq!(request.header("range"), Some("bytes=3-5"));
    assert_eq!(request.header("if-match"), Some("\"v1\""));
    let headers = [
        ("content-type", "text/plain"),
        ("content-length", "3"),
        ("etag", "v1"),
        ("x-amz-version-id", "x/y+="),
        ("content-range", "bytes 3-5/7"),
        ("x-amz-meta-name", "private"),
    ];
    let fetch = |status, h: &[(&str, &str)], b: &[u8]| {
        exchange(q, Action::GetObject, Intent::Read, status, h, b)
    };
    let reply = ok(fetch(206, &headers, b"abc"));
    assert_eq!(reply.value.bytes(), b"abc");
    assert_eq!(reply.header("x-amz-meta-name"), Some("private"));
    assert!(!alloc::format!("{reply:?}").contains("private"));
    assert!(fetch(200, &headers, b"abc").is_err());
    for bytes in [&b"ab"[..], b"abcd", b"abd"] {
        assert!(fetch(206, &headers, bytes).is_err());
    }
    for (name, other) in [
        ("etag", "v2"),
        ("x-amz-version-id", "x"),
        ("content-range", "bytes 2-4/7"),
        ("content-length", "4"),
        ("content-type", "text/html"),
    ] {
        let mut h = headers;
        for (k, v) in &mut h {
            if *k == name {
                *v = other;
            }
        }
        assert!(fetch(206, &h, b"abc").is_err());
    }
    assert!(c.get_object(id, read, 2).is_err());
    assert!(
        c.get_object(
            id,
            Read {
                metadata: &["authorization"],
                ..read
            },
            4
        )
        .is_err()
    );
}

#[test]
fn not_modified_is_a_precondition_not_a_region_redirect() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let id = ok(Object::current("object"));
    let read = Read {
        condition: Some(Condition::NotMatch(ok(ETag::new("cached")))),
        ..Default::default()
    };
    let get = || c.get_object(id, read, 3);
    let head = || c.head_object(id, read);
    assert_eq!(ok(get()).header("if-none-match"), Some("\"cached\""));
    for (status, code) in [(304, Code::Precondition), (307, Code::Region)] {
        let expected = Some(Error::Service { status, code });
        let fetch = exchange(get, Action::GetObject, Intent::Read, status, &[], b"");
        let probe = exchange(head, Action::HeadObject, Intent::Read, status, &[], b"");
        assert_eq!(fetch.err(), expected);
        assert_eq!(probe.err(), expected);
    }
}

#[test]
fn head_and_matching_full_read() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let id = ok(Object::current("object"));
    let checksum = Checksum::of(b"abc");
    let read = Read {
        expected: Some(&checksum),
        total: Some(3),
        condition: Some(Condition::UnmodifiedSince("Thu, 11 Apr 2019 08:15:33 GMT")),
        ..Default::default()
    };
    assert_eq!(c.get_object(id, read, 2).err(), Some(Error::Input));
    let h = [
        ("etag", "abc"),
        ("content-type", "application/octet-stream"),
        ("content-length", "3"),
        ("last-modified", "Thu, 11 Apr 2019 08:15:33 GMT"),
        ("x-amz-checksum-sha256", ABC),
    ];
    let head = ok(exchange(
        || c.head_object(id, read),
        Action::HeadObject,
        Intent::Read,
        200,
        &h,
        b"",
    ));
    assert_eq!(head.value.total, 3);
    assert_eq!(head.value.checksum.as_ref(), Some(&checksum));
    assert!(
        exchange(
            || c.head_object(id, read),
            Action::HeadObject,
            Intent::Read,
            200,
            h.get(..4).unwrap_or_default(),
            b""
        )
        .is_err()
    );
    let read = Read {
        checksum_mode: true,
        ..read
    };
    ok(exchange(
        || c.get_object(id, read, 3),
        Action::GetObject,
        Intent::Read,
        200,
        &h,
        b"abc",
    ));
    assert!(
        exchange(
            || c.get_object(id, read, 3),
            Action::GetObject,
            Intent::Read,
            200,
            &h,
            b"abd"
        )
        .is_err()
    );
}

#[test]
fn put_metadata_and_conditions() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let key = ok(ObjectKey::new("upload"));
    let tags = [ok(Tag::new("k+", "a b"))];
    let options = Upload {
        class: Some(StorageClass::OneZone),
        tags: &tags,
        sha256: true,
        properties: Properties {
            content_type: Some("text/plain"),
            metadata: &[("x-amz-meta-key", "private")],
            ..Default::default()
        },
        ..Default::default()
    };
    let q = || c.put_object(key, b"abc", options);
    let r = ok(q());
    assert_eq!(r.header("if-none-match"), Some("*"));
    assert_eq!(r.header("x-amz-checksum-sha256"), Some(ABC));
    assert_eq!(r.header("x-amz-tagging"), Some("k%2B=a%20b"));
    assert_eq!(r.header("x-amz-storage-class"), Some("ONEZONE_IA"));
    let reply = ok(exchange(
        q,
        Action::PutObject,
        Intent::Write,
        200,
        WRITTEN,
        b"",
    ));
    assert_eq!(reply.value.etag.as_str(), "abc");
    assert!(
        exchange(
            q,
            Action::PutObject,
            Intent::Write,
            200,
            &[("etag", "abc")],
            b""
        )
        .is_err()
    );
    let conflict = exchange(q, Action::PutObject, Intent::Write, 412, &[], b"");
    assert_eq!(
        conflict.err(),
        Some(Error::Service {
            status: 412,
            code: Code::Precondition
        })
    );
    let overwrite = Upload {
        condition: WriteCondition::Overwrite,
        ..options
    };
    assert!(
        ok(c.put_object(key, b"abc", overwrite))
            .approve(Action::PutObject, Intent::Write, budget())
            .is_err()
    );
    let bad = Upload {
        properties: Properties {
            metadata: &[("host", "hidden")],
            ..Default::default()
        },
        ..options
    };
    assert!(c.put_object(key, b"", bad).is_err());
}

#[test]
fn copy_source_binding_and_status_200_errors() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let mut source = EndpointStorage::new();
    let origin = ok(Storage::new(
        c.project(),
        c.region(),
        S3Address::Path(ok(BucketName::new("source"))),
        &mut source,
    ));
    let src = Source {
        bucket: origin,
        object: ok(ok(Object::current("a+/b")).at("x/y")),
        condition: None,
    };
    let dst = ok(ObjectKey::new("destination"));
    let q = || c.copy_object(dst, src, CopyObject::default());
    let req = ok(q());
    assert_eq!(
        req.header("x-amz-copy-source"),
        Some("/source/a%2B/b?versionId=x%2Fy")
    );
    let headers = [
        ("content-type", "application/xml"),
        ("x-amz-copy-source-version-id", "x/y"),
    ];
    let wire=b"<CopyObjectResult><LastModified>2020-03-25T11:27:33.000Z</LastModified><ETag>v1</ETag></CopyObjectResult>";
    ok(exchange(
        q,
        Action::CopyObject,
        Intent::Write,
        200,
        &headers,
        wire,
    ));
    assert!(exchange(q, Action::CopyObject, Intent::Write, 200, XML, wire).is_err());
    let failed = exchange(
        q,
        Action::CopyObject,
        Intent::Write,
        200,
        XML,
        b"<Error><Code>BadDigest</Code></Error>",
    );
    assert_eq!(
        failed.err(),
        Some(Error::Service {
            status: 200,
            code: Code::Digest
        })
    );
    let mut other = EndpointStorage::new();
    let wrong = ok(Storage::new(
        c.project(),
        Region::ItMil,
        c.address,
        &mut other,
    ));
    assert!(
        c.copy_object(
            dst,
            Source {
                bucket: wrong,
                ..src
            },
            CopyObject::default()
        )
        .is_err()
    );
    assert!(
        c.copy_object(
            dst,
            Source {
                object: ok(Object::current("unbound")),
                ..src
            },
            CopyObject::default()
        )
        .is_err()
    );
}

#[test]
fn tags_restore_and_version_delete() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let id = ok(ok(Object::current("old")).at("null"));
    let tags = [ok(Tag::new("old", "yes"))];
    let q = ok(c.put_object_tagging(id, &tags));
    assert_eq!(q.target(), "/old?tagging&versionId=null");
    ok(exchange(
        || c.put_object_tagging(id, &tags),
        Action::PutObjectTagging,
        Intent::Write,
        200,
        &[],
        b"",
    ));
    assert_eq!(
        ok(exchange(
            || c.get_object_tagging(id),
            Action::GetObjectTagging,
            Intent::Read,
            200,
            XML,
            q.body()
        ))
        .value,
        tags
    );
    ok(exchange(
        || c.delete_object_tagging(id),
        Action::DeleteObjectTagging,
        Intent::Destroy,
        204,
        &[],
        b"",
    ));
    assert!(c.restore_object(id, 0).is_err());
    assert_eq!(
        ok(exchange(
            || c.restore_object(id, 15),
            Action::RestoreObject,
            Intent::Write,
            202,
            &[],
            b""
        ))
        .value,
        Restore::Accepted
    );
    ok(exchange(
        || c.delete_object(id, Delete::default()),
        Action::DeleteObject,
        Intent::Destroy,
        204,
        &[],
        b"",
    ));
    let bypass = Delete {
        matching: Some(ok(ETag::new("abc"))),
        bypass_governance: true,
    };
    assert!(c.delete_object(ok(Object::current("old")), bypass).is_err());
    let q = ok(c.delete_object(id, bypass));
    assert_eq!(q.header("x-amz-bypass-governance-retention"), Some("true"));
    assert!(
        q.approve(Action::DeleteObject, Intent::Destroy, budget())
            .is_err()
    );
}

#[test]
fn partial_batch_deletion() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let first = ok(Object::current("a&b"));
    let set = [first, ok(first.at("v"))];
    let batch = |wire: &str| {
        exchange(
            || c.delete_objects(&set),
            Action::DeleteObjects,
            Intent::Destroy,
            200,
            XML,
            wire.as_bytes(),
        )
    };
    let wire = "<DeleteResult><Error><Key>a&amp;b</Key><VersionId>v</VersionId><Code>AccessDenied</Code></Error><Deleted><Key>a&amp;b</Key></Deleted></DeleteResult>";
    let r = ok(batch(wire));
    assert!(!r.value.all_deleted());
    assert!(matches!(
        r.value.entries().last().map(|d| &d.outcome),
        Some(Outcome::Failed(Code::Denied))
    ));
    assert!(batch("<DeleteResult/>").is_err());
    assert!(batch(&wire.replace("<VersionId>v</VersionId>", "")).is_err());
    assert!(batch(&wire.replace("a&amp;b", "other")).is_err());
    assert!(c.delete_objects(&[first, first]).is_err());
    assert!(c.delete_objects(&[first; 1001]).is_err());
}

#[test]
fn preflight_and_binary_form() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let key = ok(ObjectKey::new("upload"));
    let spec = Preflight {
        origin: "https://page.example",
        method: CorsMethod::Put,
        headers: &["x-amz-meta-key"],
    };
    let h = [
        ("access-control-allow-origin", spec.origin),
        ("access-control-allow-methods", "GET, PUT"),
        ("access-control-allow-headers", "X-Amz-Meta-Key"),
    ];
    let q = || c.options_object(key, spec);
    ok(exchange(
        q,
        Action::OptionsObject,
        Intent::Read,
        200,
        &h,
        b"",
    ));
    assert!(exchange(q, Action::OptionsObject, Intent::Read, 200, &[], b"").is_err());
    let form = Form {
        file: b"a\0\xff",
        media: "application/octet-stream",
        boundary: "fixture-boundary",
    };
    let q = || c.post_object(key, form);
    let request = ok(q());
    assert_eq!(request.target(), "/");
    assert!(request.body().windows(3).any(|s| s == form.file));
    ok(exchange(
        q,
        Action::PostObject,
        Intent::Destroy,
        200,
        &[("etag", "obj")],
        b"",
    ));
    assert!(
        c.post_object(
            key,
            Form {
                file: b"x\r\n--fixture-boundary",
                ..form
            }
        )
        .is_err()
    );
}

pub(super) fn exercise() {
    download_version_range_metadata_and_digest();
    head_and_matching_full_read();
    put_metadata_and_conditions();
    copy_source_binding_and_status_200_errors();
    tags_restore_and_version_delete();
    partial_batch_deletion();
    preflight_and_binary_form();
}
