use super::*;

fn target_error(target: &str) -> Option<ArchiveError> {
    let mut host = [0; MAX_ENDPOINT_HOST_BYTES];
    ArchiveReview::new(
        origin(false, &mut host),
        id(FUNCTION),
        ok(RequestTarget::new(target)),
        7,
        validity(START, START + 3600),
        limits(),
    )
    .err()
}

#[test]
fn signed_query_requires_every_field_exactly_once_and_no_overrides() {
    assert!(target_error(PUT).is_none());
    let (path, query) = ok(PUT.split_once('?').ok_or(()));
    for part in query.split('&') {
        let missing = query
            .split('&')
            .filter(|p| *p != part)
            .collect::<alloc::vec::Vec<_>>()
            .join("&");
        assert!(target_error(&format!("{path}?{missing}")).is_some());
        assert_eq!(
            target_error(&format!("{PUT}&{part}")),
            Some(ArchiveError::Query)
        );
        let key = ok(part.split_once('=').ok_or(())).0;
        for replacement in [
            String::from(key),
            format!("{key}="),
            part.replacen(key, &key.to_ascii_lowercase(), 1),
        ] {
            assert!(target_error(&PUT.replace(part, &replacement)).is_some());
        }
    }
    assert_eq!(target_error(path), Some(ArchiveError::Query));
    assert_eq!(target_error(&format!("{path}?")), Some(ArchiveError::Query));
    for extra in [
        "X-Auth-Token=fixture",
        "X-Amz-Security-Token=fixture",
        "response-content-type=application%2Fzip",
        "partNumber=1",
        "X-Amz-Signature%20=bad",
        "uploadId=x",
        "x-amz-date=other",
        "x-id=DeleteObject",
    ] {
        assert_eq!(
            target_error(&format!("{PUT}&{extra}")),
            Some(ArchiveError::Query)
        );
    }
}

#[test]
fn algorithm_date_region_service_and_headers_must_match_the_profile() {
    for (field, invalid) in [
        ("AWS4-HMAC-SHA256", "AWS4-HMAC-SHA1"),
        ("FIXTURE%2F", "%2F"),
        ("FIXTURE", "KEY%252Fkey"),
        ("20260101%2F", "20260102%2F"),
        ("fr-par%2F", "nl-ams%2F"),
        ("%2Fs3%2F", "%2Fsqs%2F"),
        ("aws4_request", "aws4_request%2Fextra"),
        ("T000000Z", "T246000Z"),
        ("T000000Z", "T000060Z"),
        ("T000000Z", "t000000Z"),
        ("T000000Z", "T00000aZ"),
        ("20260101", "20260229"),
        ("20260101", "20261301"),
        ("20260101", "19691230"),
        ("Signature=00", "Signature=AA"),
        ("Signature=00", "Signature=zz"),
        ("Signature=00", "Signature=0"),
    ] {
        assert_eq!(
            target_error(&PUT.replace(field, invalid)),
            Some(ArchiveError::Query),
            "{field}"
        );
    }
    for value in [
        "0",
        "01",
        "604801",
        "1.0",
        "1e4",
        "-1",
        "18446744073709551616",
    ] {
        assert_eq!(
            target_error(&PUT.replace("3600", value)),
            Some(ArchiveError::Query)
        );
    }
    for value in [
        "content-type%3Bhost",
        "content-length%3Bhost",
        "Host",
        "host%3Bhost",
        "authorization%3Bhost",
        "host%3Bx-auth-token",
        "host%3Bcontent-length%3Bcontent-type",
    ] {
        assert_eq!(
            target_error(&PUT.replace("content-length%3Bcontent-type%3Bhost", value)),
            Some(ArchiveError::Headers)
        );
    }
}

#[test]
fn review_window_and_stream_bounds_are_independent() {
    let mut host = [0; MAX_ENDPOINT_HOST_BYTES];
    let destination = origin(false, &mut host);
    let check = |size, window, limits| {
        ArchiveReview::new(
            destination,
            id(FUNCTION),
            ok(RequestTarget::new(PUT)),
            size,
            window,
            limits,
        )
    };
    let valid = validity(START, START + 3600);
    for window in [
        validity(START - 1, START + 300),
        validity(START, START + 3601),
    ] {
        assert_eq!(
            check(7, window, limits()).err(),
            Some(ArchiveError::Validity)
        );
    }
    assert_eq!(check(0, valid, limits()).err(), Some(ArchiveError::Limit));
    assert_eq!(check(8, valid, limits()).err(), Some(ArchiveError::Limit));
    let large = ok(StreamLimits::new(
        MAX_ARCHIVE_BYTES + 1,
        65536,
        5000,
        12000,
        1,
    ));
    assert!(check(MAX_ARCHIVE_BYTES, valid, large).is_ok());
    assert_eq!(
        check(MAX_ARCHIVE_BYTES + 1, valid, large).err(),
        Some(ArchiveError::Limit)
    );
    assert_eq!(
        target_error(&PUT.replace("uploads", &"a".repeat(2050))),
        Some(ArchiveError::Limit)
    );
    assert_eq!(
        target_error(&PUT.replace("uploads", "upload%20here")),
        Some(ArchiveError::Binding)
    );
    assert_eq!(
        target_error(&PUT.replace(FUNCTION, OTHER)),
        Some(ArchiveError::Binding)
    );
}

#[test]
fn response_binding_checks_the_original_request_not_just_the_s3_origin() {
    // Opaque keys need an actual control-request binding, not a filename heuristic.
    let mut origin_bytes = [0; MAX_ENDPOINT_HOST_BYTES];
    let destination = origin(true, &mut origin_bytes);
    let response = || download_url(true, GET, None);
    let mut separate = [0; MAX_ENDPOINT_HOST_BYTES];
    let other = ok(Destination::s3(
        ok(ProjectId::new(OTHER)),
        Region::FrPar,
        address(true),
        &mut separate,
    ));
    let wrong = review(other, GET);
    assert_eq!(
        response()
            .approve_archive_download(wrong, None, cost())
            .err(),
        Some(ArchiveError::Binding)
    );
    let wrong = ok(ArchiveReview::new(
        destination,
        id(OTHER),
        ok(RequestTarget::new(GET)),
        7,
        validity(START, START + 60),
        limits(),
    ));
    assert_eq!(
        response()
            .approve_archive_download(wrong, None, cost())
            .err(),
        Some(ArchiveError::Binding)
    );
    let mut nl = [0; MAX_ENDPOINT_HOST_BYTES];
    let ams = ok(Destination::s3(
        ok(ProjectId::new(PROJECT)),
        Region::NlAms,
        address(true),
        &mut nl,
    ));
    let wrong = review(ams, &GET.replace("fr-par", "nl-ams"));
    assert_eq!(
        response()
            .approve_archive_download(wrong, None, cost())
            .err(),
        Some(ArchiveError::Binding)
    );
    let mut substitution = [0; MAX_ENDPOINT_HOST_BYTES];
    let bucket = ok(Destination::s3(
        ok(ProjectId::new(PROJECT)),
        Region::FrPar,
        S3Address::VirtualHosted(ok(BucketName::new("other-bucket"))),
        &mut substitution,
    ));
    assert_eq!(
        response()
            .approve_archive_download(review(bucket, GET), None, cost())
            .err(),
        Some(ArchiveError::Binding)
    );
    for replaced in [
        GET.replace("source.zip", "other.zip"),
        GET.replace("3600", "3601"),
        GET.replace("Signature=0", "Signature=1"),
        GET.replace("FIXTURE", "OTHER"),
    ] {
        assert_eq!(
            response()
                .approve_archive_download(review(destination, &replaced), None, cost())
                .err(),
            Some(ArchiveError::Binding)
        );
    }
}

#[test]
fn response_cannot_select_another_transfer_direction_or_change_the_size() {
    let mut host = [0; MAX_ENDPOINT_HOST_BYTES];
    let destination = origin(false, &mut host);
    let target = ok(RequestTarget::new(PUT));
    let wrong = ok(ArchiveReview::new(
        destination,
        id(FUNCTION),
        target,
        6,
        validity(START, START + 60),
        limits(),
    ));
    let mut source = ok(StreamFixtureSource::new(CHUNKS));
    assert_eq!(
        upload_url(false, PUT, None)
            .approve_archive_upload(wrong, &mut source, HASH, cost())
            .err(),
        Some(ArchiveError::Binding)
    );
    assert_eq!(
        download_url(false, PUT, None)
            .approve_archive_download(review(destination, PUT), None, cost())
            .err(),
        Some(ArchiveError::Binding)
    );
    let get = format!("/function-builds{GET}");
    assert_eq!(
        upload_url(false, &get, None)
            .approve_archive_upload(review(destination, &get), &mut source, HASH, cost())
            .err(),
        Some(ArchiveError::Binding)
    );
    assert_eq!(source.observations(), 0);
}

#[test]
fn a_control_header_observation_is_not_transfer_authority() {
    let mut host = [0; MAX_ENDPOINT_HOST_BYTES];
    let destination = origin(false, &mut host);
    let mut source = ok(StreamFixtureSource::new(CHUNKS));
    for fields in [
        r#"{"content-type":["application/zip"]}"#,
        r#"{"content-length":["7.0"]}"#,
        r#"{"Content-MD5":["unsupported"]}"#,
        r#"{"x-amz-checksum-sha256":["unsupported"]}"#,
        r#"{"x-amz-content-sha256":["UNSIGNED-PAYLOAD"]}"#,
    ] {
        let response = upload_url(false, PUT, Some(fields));
        assert_eq!(
            response
                .approve_archive_upload(review(destination, PUT), &mut source, HASH, cost())
                .err(),
            Some(ArchiveError::Headers)
        );
    }
    assert_eq!(source.observations(), 0);
    let mut buffer = [0; MAX_ENDPOINT_HOST_BYTES];
    let destination = origin(true, &mut buffer);
    let response = download_url(true, GET, Some(HEADERS));
    assert_eq!(
        response
            .approve_archive_download(review(destination, GET), None, cost())
            .err(),
        Some(ArchiveError::Headers)
    );
}

#[test]
fn no_custom_origin_regional_root_or_non_storage_audience() {
    let mut buffer = [0; MAX_ENDPOINT_HOST_BYTES];
    let storage = origin(false, &mut buffer);
    let custom = AcknowledgedCustomEndpoint::new(
        ok(EndpointIdentity::new(
            EndpointScheme::Https,
            "objects.example.org",
            443,
            "/",
        )),
        CustomEndpointAcknowledgement::trusted_operator_configuration(),
    );
    let owner = ok(ProjectId::new(PROJECT));
    let mut regional = [0; MAX_ENDPOINT_HOST_BYTES];
    for destination in [
        ok(storage.with_custom_origin(custom)),
        ok(Destination::sqs(owner, Region::FrPar)),
        ok(Destination::s3(
            owner,
            Region::FrPar,
            S3Address::Regional,
            &mut regional,
        )),
    ] {
        let result = ArchiveReview::new(
            destination,
            id(FUNCTION),
            ok(RequestTarget::new(PUT)),
            7,
            validity(START, START + 60),
            limits(),
        );
        assert_eq!(result.err(), Some(ArchiveError::Binding));
    }
    assert_eq!(
        target_error(&PUT.replace(BUCKET, "other")),
        Some(ArchiveError::Binding)
    );
}

#[test]
fn impossible_progress_limits_do_not_start_partial_uploads() {
    let mut buffer = [0; MAX_ENDPOINT_HOST_BYTES];
    let destination = origin(false, &mut buffer);
    let scoped = |limits| {
        ArchiveReview::new(
            destination,
            id(FUNCTION),
            ok(RequestTarget::new(PUT)),
            7,
            validity(START, START + 60),
            limits,
        )
    };
    for limits in [
        ok(StreamLimits::new(7, 3, 2, 12, 0)),
        ok(StreamLimits::new(7, 4, 2, 4, 0)),
    ] {
        assert_eq!(scoped(limits).err(), Some(ArchiveError::Limit));
    }

    let probe = Probe::new(destination, Method::Put, PUT);
    for mode in 0..3 {
        let response = upload_url(false, PUT, None);
        let mut source = ok(StreamFixtureSource::new(CHUNKS));
        let review = ok(scoped(ok(StreamLimits::new(7, 4, 2, 5, 0))));
        let call = ok(response.approve_archive_upload(review, &mut source, HASH, cost()));
        let mut scratch = [0xa5; 3];
        let error = ok(run_upload(mode, call, &probe, &mut scratch).err().ok_or(()));
        assert_eq!(error.phase(), DeliveryPhase::NotSent);
        assert_eq!(*error.error(), ArchiveError::Limit);
        assert_eq!(source.observations(), 0);
        assert_eq!(scratch, [0; 3]);
    }
    assert_eq!(probe.calls(), 0);
}
