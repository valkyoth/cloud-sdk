//! External-consumer coverage for checked version metadata and continuations.
use cloud_sdk::{
    pagination::PaginationLimits,
    rate_limit::WallClockTimestamp,
    transport::{HeaderSensitivity, ResponseBuffer, ResponseMetadata, StatusCode, StreamLimits},
};
use cloud_sdk_cratesio::{
    discovery::DiscoveryError,
    downloads::ArtifactDownload,
    endpoint::OfficialCratesIoEndpoint,
    identifiers::{CrateName, Version},
    pagination::{Cursor, Direction, Traversal},
    query::{
        ApiPath, FixedSegment, Include, IncludeSet, Parameter, PathSegment, PerPage, Seek, Sort,
    },
    versions::{VersionContinuation, VersionRequest, VersionResponse},
    wire::JsonResponsePolicy,
};
use serde_json::{Value, json};

fn decode(
    request: VersionRequest<'_>,
    value: &Value,
) -> Result<VersionResponse, Box<dyn core::error::Error>> {
    let wire = serde_json::to_vec(value)?;
    let mut bytes = vec![0xa5; wire.len()];
    let mut headers = [0xa5; 512];
    let mut response = ResponseBuffer::new(&mut bytes, wire.len(), &mut headers);
    let mut attempt = response.writer().begin_attempt()?;
    attempt.body_mut()?.copy_from_slice(&wire);
    attempt.headers_mut()?.try_push(
        "content-type",
        b"application/json",
        HeaderSensitivity::Public,
    )?;
    attempt.commit(StatusCode::OK, wire.len(), ResponseMetadata::EMPTY)?;
    drop(attempt);
    let success = JsonResponsePolicy::new(StatusCode::OK, wire.len())?
        .admit(response, WallClockTimestamp::new(0))?;
    let decoded = request.decode(OfficialCratesIoEndpoint::production_api(), success)?;
    assert!(bytes.iter().all(|byte| *byte == 0));
    assert!(headers.iter().all(|byte| *byte == 0));
    Ok(decoded)
}

#[test]
fn exact_version_supplies_typed_archive_inputs() -> Result<(), Box<dyn core::error::Error>> {
    let mut value: Value =
        serde_json::from_str(include_str!("../src/versions/fixtures/find_version.json"))?;
    let fields = value
        .get_mut("version")
        .and_then(Value::as_object_mut)
        .ok_or(DiscoveryError::Schema)?;
    fields.insert("crate".into(), json!("My_Crate"));
    fields.insert("num".into(), json!("1.2.3-rc.1+build.01"));
    fields.insert("checksum".into(), json!("00aB7fFF".repeat(8)));
    fields.insert("yanked".into(), json!(true));
    let request = VersionRequest::detail(
        CrateName::new("my-crate")?,
        Version::new("1.2.3-rc.1+build.01")?,
    );
    let VersionResponse::Version(record) = decode(request, &value)? else {
        unreachable!("expected exact version");
    };
    assert!(record.yanked()?);
    let size = record.crate_size()?;
    let digest = record.checksum()?;
    assert_eq!(size, 1234);
    assert_eq!(digest.as_slice(), [0x00, 0xab, 0x7f, 0xff].repeat(8));
    let limits = StreamLimits::new(16 * 1024 * 1024, 8192, 4096, 16_384, 2)?;
    let mut scratch = [0; 128];
    let target = record.with_identity(|name, version| {
        ArtifactDownload::new(name, version, size, digest, limits)?.write_target(&mut scratch)
    })??;
    assert_eq!(
        target.as_str(),
        "/crates/My_Crate/My_Crate-1.2.3-rc.1%2Bbuild.01.crate"
    );
    Ok(())
}

#[test]
fn filtered_seek_preserves_version_selectors() -> Result<(), Box<dyn core::error::Error>> {
    let mut value: Value =
        serde_json::from_str(include_str!("../src/versions/fixtures/list_versions.json"))?;
    let filters = [Version::new("1.0.0")?, Version::new("1.1.0+build")?];
    let size = PerPage::new(1)?;
    let params = [
        Parameter::Sort(Sort::Semver),
        Parameter::Versions(&filters),
        Parameter::PerPage(size),
        Parameter::Seek(Seek::new("prior")?),
        Parameter::Include(IncludeSet::new(&[Include::ReleaseTracks])?),
    ];
    let request = VersionRequest::list(CrateName::new("Serde")?, &params)?;
    *value.get_mut("meta").ok_or(DiscoveryError::Schema)? = json!({
        "total": 1, "release_tracks": {},
        "next_page": concat!("?seek=after&nums%5B%5D=1.0.0&nums%5B%5D=1.1.0%2Bbuild",
            "&include=release_tracks&sort=semver&per_page=1")
    });
    let VersionResponse::Versions(page) = decode(request, &value)? else {
        unreachable!("expected page");
    };
    let VersionContinuation::Next(link) = page.next else {
        unreachable!("full page requires continuation");
    };
    let parts = [
        PathSegment::Fixed(FixedSegment::Crates),
        PathSegment::Crate(request.crate_name()),
        PathSegment::Fixed(FixedSegment::Versions),
    ];
    let query = request.query().ok_or(DiscoveryError::Binding)?;
    let checked = link.validate(
        OfficialCratesIoEndpoint::production_api(),
        ApiPath::new(&parts)?,
        query,
        Direction::Next,
    )?;
    let mut traversal = Traversal::new(PaginationLimits::new(2, 1, 256)?, size);
    traversal.admit(page.versions.len(), Some(&checked))?;
    let Cursor::Seek(seek) = checked.cursor() else {
        unreachable!("expected seek link");
    };
    let mut next = query.parameters().to_vec();
    next.retain(|p| !matches!(p, Parameter::Seek(_)));
    next.push(Parameter::Seek(seek));
    let request = VersionRequest::list(request.crate_name(), &next)?;
    assert_eq!(
        request.write_target(&mut [0; 256])?.as_str(),
        concat!(
            "/api/v1/crates/Serde/versions?include=release_tracks&nums%5B%5D=1.0.0",
            "&nums%5B%5D=1.1.0%2Bbuild&per_page=1&seek=after&sort=semver"
        )
    );
    let tail = json!({"versions":[], "meta":{"total":0, "release_tracks":{}, "next_page":null}});
    let VersionResponse::Versions(page) = decode(request, &tail)? else {
        unreachable!("expected tail page");
    };
    assert!(matches!(page.next, VersionContinuation::End));
    traversal.admit(page.versions.len(), None)?;
    Ok(())
}

#[test]
fn external_consumer_enumerates_dynamic_metadata() -> Result<(), Box<dyn core::error::Error>> {
    let mut value: Value =
        serde_json::from_str(include_str!("../src/versions/fixtures/list_versions.json"))?;
    *value
        .pointer_mut("/versions/0/features")
        .ok_or(DiscoveryError::Schema)? = json!({"future-feature": ["dep:new"], "another": []});
    let meta = value
        .get_mut("meta")
        .and_then(Value::as_object_mut)
        .ok_or(DiscoveryError::Schema)?;
    meta.insert(
        "release_tracks".into(),
        json!({"1": {"highest": "1.0.0", "count": 42, "yanked": false,
                     "first_published":"2019-12-13T13:46:41Z", "last_published":"2026-07-20T17:06:09Z"},
               "2": {"highest": "2.0.0", "count": 1, "yanked": true,
                     "first_published":"2026-07-20T17:06:09Z", "last_published":"2026-07-20T17:06:09Z"}}),
    );
    meta.insert("future_empty".into(), json!({}));
    meta.insert("future_null".into(), Value::Null);
    let tracks = [Include::ReleaseTracks];
    let parameters = [
        Parameter::PerPage(PerPage::DEFAULT),
        Parameter::Include(IncludeSet::new(&tracks)?),
    ];
    let request = VersionRequest::list(CrateName::new("serde")?, &parameters)?;
    let VersionResponse::Versions(page) = decode(request, &value)? else {
        unreachable!("version fixture returned wrong response variant");
    };
    let record = page.versions.first().ok_or(DiscoveryError::Schema)?;
    assert!(!record.yanked()?);
    let features = record.fields().required("features")?;
    let mut names = Vec::new();
    features.visit_fields(|name, value| {
        names.push((name.to_owned(), value.array()?.len()));
        Ok(())
    })?;
    names.sort();
    assert_eq!(names, [("another".into(), 0), ("future-feature".into(), 1)]);
    let tracks = page.meta.required("release_tracks")?;
    let mut releases = Vec::new();
    tracks.visit_fields(|name, value| {
        let highest = value.required("highest")?;
        let count = value.required("count")?.count(42)?;
        releases.push((name.to_owned(), highest.with_text(str::to_owned)?, count));
        Ok(())
    })?;
    releases.sort();
    assert_eq!(
        releases,
        [
            ("1".into(), "1.0.0".into(), 42),
            ("2".into(), "2.0.0".into(), 1)
        ]
    );
    let mut calls = 0;
    assert_eq!(
        features.visit_fields(|_, _| {
            calls += 1;
            Err(DiscoveryError::Limit)
        }),
        Err(DiscoveryError::Limit)
    );
    assert_eq!(calls, 1);
    let total = page.meta.required("total")?;
    assert_eq!(total.count(0), Err(DiscoveryError::Value));
    assert!(matches!(
        page.meta.required("missing"),
        Err(DiscoveryError::Schema)
    ));
    let null = page.meta.required("future_null")?;
    assert!(null.is_null());
    assert_eq!(null.count(u64::MAX), Err(DiscoveryError::Schema));
    page.meta
        .required("future_empty")?
        .visit_fields(|_, _| unreachable!("empty object visitor ran"))?;
    assert_eq!(
        total.visit_fields(|_, _| unreachable!("non-object visitor ran")),
        Err(DiscoveryError::Schema)
    );
    assert_eq!(format!("{features:?}"), "DiscoveryValue([redacted])");
    assert_eq!(format!("{tracks:?}"), "DiscoveryValue([redacted])");
    Ok(())
}
