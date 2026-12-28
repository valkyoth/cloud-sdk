//! Public examples from the S3 developer guide; never exposed as allowed origins.
use super::*;

pub(super) fn example(scope: AuthenticationScope<'_>) -> SigningCredentials<'_> {
    // AWS's public, fictitious test vector, not a credential from an account.
    ok(SigningCredentials::new(
        scope,
        "AKIAIOSFODNN7EXAMPLE",
        b"wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        None,
    ))
}

pub(super) fn domain(origin: EndpointIdentity<'_>) -> Binding<'_> {
    Binding {
        endpoint: origin,
        service: Service::S3,
        region: "us-east-1",
    }
}

#[test]
fn s3_get_range() {
    let aws = fixture("examplebucket.s3.amazonaws.com", "s3");
    let headers = [ok(RequestHeader::new("Range", "bytes=0-9"))];
    let request = aws.prepare(Method::Get, "/test.txt", b"", &headers);
    let credentials = example(aws.scope);
    assert!(matches!(
        sign(request, &credentials, NOW),
        Err(SigningError::Scope)
    ));
    let (signed, _) = ok(compose(
        request,
        domain(aws.origin),
        &credentials,
        NOW,
        Mode::Header,
    ));
    assert_eq!(
        authorization(&signed, aws.origin),
        concat!(
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, ",
            "SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, ",
            "Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        )
    );
}

#[test]
fn s3_share_object() {
    let aws = fixture("examplebucket.s3.amazonaws.com", "s3");
    let request = aws.prepare(Method::Get, "/test.txt", b"", &[]);
    let credentials = example(aws.scope);
    assert!(matches!(
        presign(request, &credentials, NOW, 86400),
        Err(SigningError::Scope)
    ));
    let (signed, _) = ok(compose(
        request,
        domain(aws.origin),
        &credentials,
        NOW,
        Mode::Query(86400),
    ));
    ok(signed.with_presigned_url(NOW, |url| {
        assert_eq!(
            url,
            concat!(
                "https://examplebucket.s3.amazonaws.com/test.txt?X-Amz-Algorithm=AWS4-HMAC-SHA256",
                "&X-Amz-Credential=AKIAIOSFODNN7EXAMPLE%2F20130524%2Fus-east-1%2Fs3%2Faws4_request",
                "&X-Amz-Date=20130524T000000Z&X-Amz-Expires=86400&X-Amz-SignedHeaders=host",
                "&X-Amz-Signature=aeeed9bbccd4d02ee5c0109b86d86835f995330da4c265957d157751f604d404"
            )
        )
    }));
}
