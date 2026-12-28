use super::*;
use alloc::format;

#[test]
fn utc_date_and_scope_roll_over_together() {
    let site = fixture(S3, "s3");
    let request = site.prepare(Method::Get, "/key", b"", &[]);
    for (seconds, expected) in [
        (0, "19700101T000000Z"),
        (86_399, "19700101T235959Z"),
        (86_400, "19700102T000000Z"),
        (951_782_400, "20000229T000000Z"),
        (1_709_251_199, "20240229T235959Z"),
        (1_709_251_200, "20240301T000000Z"),
        (4_107_542_400, "21000301T000000Z"),
        (12_622_780_800, "23700101T000000Z"),
        (13_574_563_200, "24000229T000000Z"),
        (253_402_300_799, "99991231T235959Z"),
    ] {
        let issued = UnixTime::from_seconds(seconds);
        let signed = ok(sign(request, &site.credentials(), issued));
        let (head, _) = ok(signed.open(site.origin, issued));
        assert_eq!(header(&head, "x-amz-date"), expected);
        let date = expected.split_at(8).0;
        assert!(
            header(&head, "authorization").contains(&format!("/{date}/fr-par/s3/aws4_request"))
        );
    }
    for seconds in [253_402_300_800, u64::MAX] {
        assert!(matches!(
            sign(
                request,
                &site.credentials(),
                UnixTime::from_seconds(seconds)
            ),
            Err(SigningError::Timestamp)
        ));
    }
}

#[test]
fn presign_deadline_and_header_freshness_are_exclusive() {
    let site = fixture(S3, "s3");
    let request = site.prepare(Method::Get, "/key", b"", &[]);
    for duration in [0, 604_801, u32::MAX] {
        assert!(matches!(
            presign(request, &site.credentials(), NOW, duration),
            Err(SigningError::Expiry)
        ));
    }
    let before = UnixTime::from_seconds(NOW.as_seconds().saturating_sub(1));
    for duration in [1, MAX_PRESIGN_LIFETIME] {
        let signed = ok(presign(request, &site.credentials(), NOW, duration));
        let end = NOW.as_seconds().saturating_add(u64::from(duration));
        assert_eq!(signed.expires_at(), UnixTime::from_seconds(end));
        assert_eq!(
            signed.with_presigned_url(before, |_| ()),
            Err(SigningError::Stale)
        );
        assert_eq!(
            signed.with_presigned_url(signed.expires_at(), |_| ()),
            Err(SigningError::Stale)
        );
        assert_eq!(
            signed.with_presigned_url(UnixTime::from_seconds(end.saturating_sub(1)), |_| ()),
            Ok(())
        );
    }
    let header = ok(sign(request, &site.credentials(), NOW));
    assert_eq!(
        header.expires_at().as_seconds(),
        NOW.as_seconds().saturating_add(900)
    );
    assert!(matches!(
        header.open(site.origin, before),
        Err(SigningError::Stale)
    ));
    assert!(matches!(
        header.open(site.origin, header.expires_at()),
        Err(SigningError::Stale)
    ));
    assert_eq!(
        header.with_presigned_url(NOW, |_| ()),
        Err(SigningError::Unsupported)
    );
}

#[test]
fn no_presigned_grant_outlives_the_credential() {
    let site = fixture(S3, "s3");
    let request = site.prepare(Method::Put, "/key", b"body", &[]);
    let end = UnixTime::from_seconds(NOW.as_seconds().saturating_add(5));
    let credentials = ok(SigningCredentials::new(
        site.scope,
        "TEST",
        b"example",
        Some(end),
    ));
    assert!(matches!(
        sign(request, &credentials, end),
        Err(SigningError::Stale)
    ));
    assert!(matches!(
        presign(request, &credentials, NOW, 6),
        Err(SigningError::Expiry)
    ));
    assert_eq!(ok(presign(request, &credentials, NOW, 5)).expires_at(), end);
    assert_eq!(ok(sign(request, &credentials, NOW)).expires_at(), end);
    let mut stream = ok(sign_stream(
        request,
        &credentials,
        NOW,
        StreamingVariant::Signed,
        8192,
    ));
    assert_eq!(stream.expires_at(), end);
    assert!(matches!(
        stream.open(site.origin, end),
        Err(SigningError::Stale)
    ));
}
