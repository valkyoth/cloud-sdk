use super::*;
use bucket::*;

#[test]
fn discovery_escaped_page_filters_and_identity() {
    let mut scratch = EndpointStorage::new();
    let service = ok(ok(Storage::new(
        ok(ProjectId::new(PROJECT)),
        Region::FrPar,
        S3Address::Regional,
        &mut scratch,
    ))
    .with_expected_owner(PROJECT));
    let page = ListBuckets {
        max: Some(2),
        prefix: Some("demo"),
        continuation: Some("a+b/="),
        regional: true,
    };
    let q = ok(service.list_buckets(page));
    assert_eq!(
        q.target(),
        "/?max-buckets=2&continuation-token=a%2Bb%2F%3D&prefix=demo&bucket-region=fr-par"
    );
    let list = |wire: &str| {
        exchange(
            || service.list_buckets(page),
            Action::ListBuckets,
            Intent::Read,
            200,
            XML,
            wire.as_bytes(),
        )
    };
    let wire = "<ListAllMyBucketsResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">
      <Owner><ID>11111111-1111-4111-8111-111111111111</ID></Owner>
      <Buckets><Bucket><Name>demo-bucket</Name><CreationDate>2018-09-12T11:54:02.000Z</CreationDate>
      <BucketRegion>fr-par</BucketRegion></Bucket></Buckets><ContinuationToken>next</ContinuationToken>
      </ListAllMyBucketsResult>";
    let p = ok(list(wire)).value;
    assert_eq!(p.buckets.len(), 1);
    assert_eq!(p.next.as_ref().map(Text::as_str), Some("next"));
    for (from, to) in [
        (PROJECT, OTHER),
        ("demo-bucket", "other-bucket"),
        ("fr-par", "nl-ams"),
        ("next", "a+b/="),
    ] {
        assert!(list(&wire.replace(from, to)).is_err());
    }
    assert!(
        service
            .list_buckets(ListBuckets {
                max: Some(0),
                ..page
            })
            .is_err()
    );
    assert!(service.with_expected_owner("spoof").is_err());
}

#[test]
fn bucket_operations_and_no_recursive_cleanup() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    ok(exchange(
        || c.create_bucket(CreateBucket::default()),
        Action::CreateBucket,
        Intent::Write,
        200,
        &[],
        b"",
    ));
    let locked = CreateBucket {
        location_constraint: true,
        object_lock: true,
    };
    let req = ok(c.create_bucket(locked));
    assert_eq!(req.header("x-amz-bucket-object-lock-enabled"), Some("true"));
    assert!(
        ok(core::str::from_utf8(req.body()))
            .contains("<LocationConstraint>fr-par</LocationConstraint>")
    );
    ok(exchange(
        || c.create_bucket(locked),
        Action::CreateBucket,
        Intent::Irreversible,
        200,
        &[],
        b"",
    ));
    let c = ok(c.with_expected_owner(PROJECT));
    assert!(c.create_bucket(locked).is_err());
    assert_eq!(
        ok(c.head_bucket()).header("x-amz-expected-bucket-owner"),
        Some(PROJECT)
    );
    ok(exchange(
        || c.head_bucket(),
        Action::HeadBucket,
        Intent::Read,
        200,
        &[],
        b"",
    ));
    ok(exchange(
        || c.delete_bucket(),
        Action::DeleteBucket,
        Intent::Destroy,
        204,
        &[],
        b"",
    ));
    let failure = exchange(
        || c.delete_bucket(),
        Action::DeleteBucket,
        Intent::Destroy,
        409,
        XML,
        b"<Error><Code>BucketNotEmpty</Code></Error>",
    );
    assert_eq!(
        failure.err(),
        Some(Error::Service {
            status: 409,
            code: Code::Conflict
        })
    );
    let read = |b: &[u8]| {
        exchange(
            || c.get_bucket_location(),
            Action::GetBucketLocation,
            Intent::Read,
            200,
            XML,
            b,
        )
    };
    assert_eq!(
        ok(read(b"<LocationConstraint>fr-par</LocationConstraint>")).value,
        Region::FrPar
    );
    assert_eq!(
        read(b"<LocationConstraint>pl-waw</LocationConstraint>").err(),
        Some(Error::Scope)
    );
}

#[test]
fn versioning_and_bucket_namespaces() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let read = |b: &[u8]| {
        exchange(
            || c.get_bucket_versioning(),
            Action::GetBucketVersioning,
            Intent::Read,
            200,
            XML,
            b,
        )
    };
    for (state, intent) in [
        (Versioning::Enabled, Intent::Irreversible),
        (Versioning::Suspended, Intent::Destroy),
    ] {
        let q = ok(c.put_bucket_versioning(state));
        assert_eq!(ok(read(q.body())).value, Some(state));
        ok(exchange(
            || c.put_bucket_versioning(state),
            Action::PutBucketVersioning,
            intent,
            200,
            &[],
            b"",
        ));
    }
    let old = "<VersioningConfiguration xmlns=\"http://s3.fr-par.scw.cloud/fixture-bucket/doc/2006-03-01/\"><Status>Enabled</Status></VersioningConfiguration>";
    assert_eq!(ok(read(old.as_bytes())).value, Some(Versioning::Enabled));
    assert!(read(old.replace(BUCKET, "other").as_bytes()).is_err());
    assert_eq!(ok(read(b"<VersioningConfiguration/>")).value, None);
    for content in [
        "<Status>On</Status>",
        "<MFADelete>Enabled</MFADelete>",
        "<Status>Enabled</Status><Status>Suspended</Status>",
    ] {
        assert!(
            read(
                alloc::format!("<VersioningConfiguration>{content}</VersioningConfiguration>")
                    .as_bytes()
            )
            .is_err()
        );
    }
}

#[test]
fn tags_digest_escaping_duplicate_and_replacement() {
    assert_eq!(
        ok(digest::content_md5(b"abc")).as_str(),
        "kAFQmDzST7DWlj99KOF/cg=="
    );
    assert_eq!(
        ok(digest::content_md5(b"")).as_str(),
        "1B2M2Y8AsgTpgAmY7PhCfg=="
    );
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let tags = [
        ok(Tag::new("one", "</Value><Other>&")),
        ok(Tag::new("two", "")),
    ];
    let write = ok(c.put_bucket_tagging(&tags));
    assert_eq!(write.target(), "/?tagging");
    let md5 = ok(digest::content_md5(write.body()));
    assert_eq!(write.header("content-md5"), Some(md5.as_str()));
    assert!(ok(core::str::from_utf8(write.body())).contains("&lt;/Value"));
    ok(exchange(
        || c.put_bucket_tagging(&tags),
        Action::PutBucketTagging,
        Intent::Write,
        200,
        &[],
        b"",
    ));
    let got = ok(exchange(
        || c.get_bucket_tagging(),
        Action::GetBucketTagging,
        Intent::Read,
        200,
        XML,
        write.body(),
    ));
    assert_eq!(got.value, tags);
    ok(exchange(
        || c.delete_bucket_tagging(),
        Action::DeleteBucketTagging,
        Intent::Destroy,
        204,
        &[],
        b"",
    ));
    assert!(c.put_bucket_tagging(&[]).is_err());
    assert!(
        c.put_bucket_tagging(&[ok(Tag::new("x", "a")), ok(Tag::new("x", "b"))])
            .is_err()
    );
    assert!(Tag::new("aws:hidden", "value").is_err());
}

#[test]
fn cors_round_trip_and_invalid_origins() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let mut rules = [CorsRule {
        id: Some(ok(Text::new("web"))),
        origins: vec![
            ok(Text::new("https://*.example.com")),
            ok(Text::new("http://localhost:9000")),
        ],
        methods: vec![CorsMethod::Get, CorsMethod::Head],
        allowed_headers: vec![ok(Text::new("x-amz-*"))],
        expose_headers: vec![ok(Text::new("ETag"))],
        max_age_seconds: Some(3600),
    }];
    let write = ok(c.put_bucket_cors(&rules));
    ok(exchange(
        || c.put_bucket_cors(&rules),
        Action::PutBucketCors,
        Intent::Security,
        200,
        &[],
        b"",
    ));
    assert_eq!(
        ok(exchange(
            || c.get_bucket_cors(),
            Action::GetBucketCors,
            Intent::Read,
            200,
            XML,
            write.body()
        ))
        .value,
        rules
    );
    ok(exchange(
        || c.delete_bucket_cors(),
        Action::DeleteBucketCors,
        Intent::Security,
        204,
        &[],
        b"",
    ));
    for origin in [
        "https://user@other.example",
        "https://example.com/",
        "file:///tmp/x",
        "https://*.*.example",
        "https://host:0",
    ] {
        let [rule] = &mut rules;
        rule.origins = vec![ok(Text::new(origin))];
        assert!(c.put_bucket_cors(&rules).is_err());
    }
}

#[test]
fn lifecycle_round_trip_and_conflicting_actions() {
    let mut scratch = EndpointStorage::new();
    let c = storage(&mut scratch);
    let mut rules = [
        LifecycleRule {
            id: Some(ok(Text::new("archive"))),
            enabled: true,
            filter: Filter {
                prefix: Some(ok(Text::new("reports/"))),
                tags: vec![ok(Tag::new("state", "old"))],
            },
            transitions: vec![
                Transition {
                    tier: Tier::OneZone,
                    at: Timing::Days(5),
                },
                Transition {
                    tier: Tier::Glacier,
                    at: Timing::Days(90),
                },
            ],
            expiration: Some(Expiration::At(Timing::Days(180))),
            noncurrent_expiration: Some(Noncurrent {
                days: 120,
                keep: Some(2),
            }),
            noncurrent_transitions: vec![NoncurrentTransition {
                tier: Tier::Glacier,
                after: Noncurrent {
                    days: 60,
                    keep: None,
                },
            }],
            abort_after_days: None,
        },
        LifecycleRule {
            abort_after_days: Some(7),
            expiration: Some(Expiration::DeleteMarker),
            ..Default::default()
        },
    ];
    let q = ok(c.put_bucket_lifecycle_configuration(&rules));
    ok(exchange(
        || c.put_bucket_lifecycle_configuration(&rules),
        Action::PutBucketLifecycleConfiguration,
        Intent::Destroy,
        200,
        &[],
        b"",
    ));
    assert_eq!(
        ok(exchange(
            || c.get_bucket_lifecycle_configuration(),
            Action::GetBucketLifecycleConfiguration,
            Intent::Read,
            200,
            XML,
            q.body()
        ))
        .value,
        rules
    );
    ok(exchange(
        || c.delete_bucket_lifecycle(),
        Action::DeleteBucketLifecycle,
        Intent::Destroy,
        204,
        &[],
        b"",
    ));
    let [first, _] = &mut rules;
    first.transitions.reverse();
    assert!(c.put_bucket_lifecycle_configuration(&rules).is_err());
    let [first, _] = &mut rules;
    first.transitions.reverse();
    first.abort_after_days = Some(1);
    assert!(c.put_bucket_lifecycle_configuration(&rules).is_err());
    assert!(
        c.put_bucket_lifecycle_configuration(&[LifecycleRule::default()])
            .is_err()
    );
}

pub(super) fn exercise() {
    discovery_escaped_page_filters_and_identity();
    bucket_operations_and_no_recursive_cleanup();
    versioning_and_bucket_namespaces();
    tags_digest_escaping_duplicate_and_replacement();
    cors_round_trip_and_invalid_origins();
    lifecycle_round_trip_and_conflicting_actions();
}
