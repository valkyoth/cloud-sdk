use super::*;
use alloc::format;
use cloud_sdk::transport::{FormQuery, HeaderError, RegionEndpoint, RequestPath, RequestQuery};

#[test]
fn rejects_bad_credentials_and_wrong_purpose() {
    let site = fixture(S3, "s3");
    let request = site.prepare(Method::Get, "/key", b"", &[]);
    for id in ["", "key space", "key/other", "x,y", "bad%id", "bad\r\n"] {
        assert!(matches!(
            SigningCredentials::new(site.scope, id, b"example", None),
            Err(SigningError::Credential)
        ));
    }
    for secret in [b"".as_slice(), b"\0", b"key with space", &[b'x'; 257]] {
        assert!(matches!(
            SigningCredentials::new(site.scope, "KEY", secret, None),
            Err(SigningError::Credential)
        ));
    }
    for scope in [
        AuthenticationScope::unscoped(),
        site.scope.with_provider(ok(ProviderId::new("other"))),
        site.scope.with_service(ok(ServiceId::new("sqs"))),
        site.scope
            .with_endpoint(endpoint("examplebucket.s3.nl-ams.scw.cloud")),
        site.scope.with_tenant(ok(ScopeValue::new("other"))),
        site.scope.with_audience(ok(ScopeValue::new("other"))),
    ] {
        let wrong = ok(SigningCredentials::new(scope, "KEY", b"example", None));
        assert!(matches!(
            sign(request, &wrong, NOW),
            Err(SigningError::Scope)
        ));
    }
}

#[test]
fn rejects_untrusted_origins_even_when_credential_and_request_agree() {
    for (host, service) in [
        ("api.scaleway.com", "s3"),
        ("s3.ams-nl.scw.cloud", "s3"),
        ("s3.fr-par.scw.cloud.example", "s3"),
        ("foo.bar.s3.fr-par.scw.cloud", "s3"),
        ("xn--example.s3.fr-par.scw.cloud", "s3"),
        ("sns.mnq.pl-waw.scaleway.com", "sns"),
        ("sqs.mnq.zz-zzz.scaleway.com", "sqs"),
        (S3, "sqs"),
        (SNS, "s3"),
        (SQS, "sns"),
    ] {
        let site = fixture(host, service);
        assert!(matches!(
            sign(
                site.prepare(Method::Get, "/", b"", &[]),
                &site.credentials(),
                NOW
            ),
            Err(SigningError::Scope)
        ));
    }
    let mut site = fixture(S3, "s3");
    let provider = site.provider.provider_id();
    let service = site.provider.service_id();
    let signed = ok(sign(
        site.prepare(Method::Get, "/key", b"", &[]),
        &site.credentials(),
        NOW,
    ));
    for origin in [
        ok(EndpointIdentity::new(EndpointScheme::Http, S3, 443, "/")),
        ok(EndpointIdentity::new(EndpointScheme::Https, S3, 8443, "/")),
        ok(EndpointIdentity::new(EndpointScheme::Https, S3, 443, "/v1")),
        endpoint("other.s3.fr-par.scw.cloud"),
    ] {
        assert!(matches!(signed.open(origin, NOW), Err(SigningError::Scope)));
    }
    let region = ok(RegionEndpoint::new("nl-ams", site.origin));
    site.provider = ProviderService::new(provider, service, EndpointPolicy::region_derived(region));
    assert!(matches!(
        sign(
            site.prepare(Method::Get, "/key", b"", &[]),
            &site.credentials(),
            NOW
        ),
        Err(SigningError::Scope)
    ));
    site.provider = ProviderService::new(provider, service, EndpointPolicy::fixed(site.origin));
    site.policy = AuthenticationScopePolicy::new(
        Required(provider),
        Required(service),
        cloud_sdk::authentication::ScopeRequirement::Optional(site.origin),
        Forbidden,
        Forbidden,
        Required(ok(ScopeValue::new("project-id"))),
    );
    assert!(matches!(
        sign(
            site.prepare(Method::Get, "/key", b"", &[]),
            &site.credentials(),
            NOW
        ),
        Err(SigningError::Scope)
    ));
}

#[test]
fn rejects_conflicting_query_and_header_ownership() {
    let site = fixture(S3, "s3");
    for key in [
        "X-AMZ-Date",
        "x-Amz-Signature",
        "X-Amz-Security-Token",
        "X-Amz-Credential",
        "AWSAccessKeyId",
        "Signature",
    ] {
        let target = format!("/key?first=ok&{key}=test");
        let request = site.prepare(Method::Get, &target, b"", &[]);
        assert!(matches!(
            sign(request, &site.credentials(), NOW),
            Err(SigningError::Query)
        ));
        assert!(matches!(
            presign(request, &site.credentials(), NOW, 1),
            Err(SigningError::Query)
        ));
    }
    for (name, value) in [
        ("x-AmZ-dAte", "20190524T000000Z"),
        ("Date", "anything"),
        ("X-Amz-Content-Sha256", "UNSIGNED-PAYLOAD"),
        ("X-Auth-Token", "token"),
        ("x-amz-security-token", "token"),
        ("x-amz-trailer", "test"),
        ("x-amz-region-set", "*"),
        ("Content-Encoding", "gzip, AWS-Chunked"),
    ] {
        let entries = [ok(RequestHeader::new(name, value))];
        let request = site.prepare(Method::Get, "/key", b"", &entries);
        assert!(matches!(
            sign(request, &site.credentials(), NOW),
            Err(SigningError::Header)
        ));
    }
    let entries = [
        ok(RequestHeader::new("Range", "bytes=0-4")),
        ok(RequestHeader::new("range", "bytes=1-2")),
    ];
    assert!(matches!(
        RequestHeaders::new(&entries),
        Err(HeaderError::DuplicateName)
    ));
    for name in [
        "Host",
        "Authorization",
        "content-length",
        "transfer-encoding",
    ] {
        assert!(matches!(
            RequestHeader::new(name, "bad"),
            Err(HeaderError::ReservedRequestHeader)
        ));
    }
    assert!(RequestHeader::new("custom", "bad\r\n").is_err());
    let checksum = [ok(RequestHeader::new("X-Amz-Checksum-SHA256", "forged"))];
    let request = site.prepare(Method::Put, "/key", b"body", &checksum);
    assert!(matches!(
        presign(request, &site.credentials(), NOW, 1),
        Err(SigningError::Header)
    ));
    assert!(matches!(
        sign_stream(
            request,
            &site.credentials(),
            NOW,
            StreamingVariant::SignedSha256Trailer,
            8192
        ),
        Err(SigningError::Header)
    ));
}

#[test]
fn rejects_ambiguous_path_and_form_query() {
    for invalid in [
        "/.", "/a/..", "//key", "/a//key", "/%2F", "/%5C", "/%2b", "/%41", "/%", "/%0A", "/?a=b+c",
    ] {
        assert!(RequestTarget::new(invalid).is_err());
    }
    let site = fixture(S3, "s3");
    let request = site.prepare(Method::Get, "/a+b", b"", &[]);
    assert!(matches!(
        sign(request, &site.credentials(), NOW),
        Err(SigningError::Operation)
    ));
    let mut scratch = [0; 128];
    let form = ok(FormQuery::new("term=a+b"));
    let target = ok(RequestTarget::assemble(
        ok(RequestPath::new("/key")),
        RequestQuery::Form(form),
        &mut scratch,
    ));
    let raw = site.prepare_raw(TransportRequest::new(Method::Get, target));
    assert!(matches!(
        sign(raw, &site.credentials(), NOW),
        Err(SigningError::Operation)
    ));
    let prepared = raw.with_operation_id(ok(OperationId::new("test")));
    assert!(matches!(
        sign(prepared, &site.credentials(), NOW),
        Err(SigningError::Query)
    ));
}

#[test]
fn rejects_unsupported_modes_and_ambiguous_upload_selectors() {
    for site in [fixture(SQS, "sqs"), fixture(SNS, "sns")] {
        let request = site.prepare(Method::Post, "/queue", b"part", &[]);
        assert!(matches!(
            presign(request, &site.credentials(), NOW, 60),
            Err(SigningError::Unsupported)
        ));
        assert!(matches!(
            sign_stream(
                request,
                &site.credentials(),
                NOW,
                StreamingVariant::Signed,
                8192
            ),
            Err(SigningError::Unsupported)
        ));
        let wrong_method = site.prepare(Method::Delete, "/queue", b"", &[]);
        assert!(matches!(
            sign(wrong_method, &site.credentials(), NOW),
            Err(SigningError::Operation)
        ));
    }
    let site = fixture(S3, "s3");
    for method in [Method::Patch, Method::Get, Method::Head, Method::Delete] {
        let request = site.prepare(method, "/key", b"unexpected", &[]);
        assert!(matches!(
            sign(request, &site.credentials(), NOW),
            Err(SigningError::Operation)
        ));
    }
    for target in [
        "/",
        "/key?acl",
        "/key?uploadId=id",
        "/key?partNumber=2",
        "/key?partNumber=1&uploadId=id&uploadId=id",
    ] {
        let request = site.prepare(Method::Put, target, b"part", &[]);
        assert!(matches!(
            presign(request, &site.credentials(), NOW, 60),
            Err(SigningError::Unsupported)
        ));
        assert!(matches!(
            sign_stream(
                request,
                &site.credentials(),
                NOW,
                StreamingVariant::Signed,
                8192
            ),
            Err(SigningError::Unsupported)
        ));
    }
    let copy = [ok(RequestHeader::new(
        "x-amz-copy-source",
        "/bucket/another",
    ))];
    let request = site.prepare(Method::Put, "/key", b"", &copy);
    assert!(matches!(
        presign(request, &site.credentials(), NOW, 60),
        Err(SigningError::Unsupported)
    ));
    let request = site.prepare(Method::Put, "/key?uploadId=id&partNumber=1", b"part", &[]);
    assert!(
        sign_stream(
            request,
            &site.credentials(),
            NOW,
            StreamingVariant::Signed,
            8192
        )
        .is_ok()
    );
    assert!(presign(request, &site.credentials(), NOW, 60).is_ok());
}

#[test]
fn checks_full_header_and_target_limits_after_adding_authorization() {
    let site = fixture(S3, "s3");
    let path = format!("/{}", "x".repeat(8191));
    let request = site.prepare(Method::Get, &path, b"", &[]);
    assert!(sign(request, &site.credentials(), NOW).is_ok());
    assert!(matches!(
        presign(request, &site.credentials(), NOW, 60),
        Err(SigningError::Limit)
    ));
    let names: alloc::vec::Vec<_> = (0..32).map(|id| format!("name-{id}")).collect();
    let headers: alloc::vec::Vec<_> = names
        .iter()
        .map(|name| ok(RequestHeader::new(name, "value")))
        .collect();
    let request = site.prepare(Method::Get, "/key", b"", &headers);
    assert!(matches!(
        sign(request, &site.credentials(), NOW),
        Err(SigningError::Limit)
    ));
}
