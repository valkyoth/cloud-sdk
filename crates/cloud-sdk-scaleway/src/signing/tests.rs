use super::*;
mod aws;
mod dispatch;
mod failures;
mod streaming;
mod time;
mod vectors;
use cloud_sdk::{
    ProviderId, ServiceId,
    authentication::{
        AuthenticationScope, AuthenticationScopePolicy,
        ScopeRequirement::{Forbidden, Required},
        ScopeValue,
    },
    operation::{
        ContentTypePolicy, CostIntent, OperationId, OperationImpact, OperationMetadata,
        ProviderService, RequestBodySensitivity, RequestIdPolicy, RequestSemantics,
        ResponseBodyPolicy, ResponsePolicy, RetryEligibility,
    },
    transport::{
        EndpointIdentity, EndpointPolicy, EndpointScheme, MediaType, RawResponsePolicy,
        RequestHeader, RequestHeaders, RequestTarget, ResponseMediaPolicy, StatusCode,
        TransportRequest,
    },
};

const NOW: UnixTime = UnixTime::from_seconds(1_369_353_600);
const S3: &str = "examplebucket.s3.fr-par.scw.cloud";
const SQS: &str = "sqs.mnq.fr-par.scaleway.com";
const SNS: &str = "sns.mnq.nl-ams.scaleway.com";

fn ok<T, E: core::fmt::Debug>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|e| unreachable!("fixture construction failed: {e:?}"))
}

fn endpoint(host: &str) -> EndpointIdentity<'_> {
    ok(EndpointIdentity::new(EndpointScheme::Https, host, 443, "/"))
}

struct Fixture<'a> {
    origin: EndpointIdentity<'a>,
    scope: AuthenticationScope<'a>,
    provider: ProviderService<'a>,
    policy: AuthenticationScopePolicy<'a>,
}

fn fixture<'a>(host: &'a str, service: &'static str) -> Fixture<'a> {
    let origin = endpoint(host);
    let provider = ok(ProviderId::new("scaleway"));
    let service = ok(ServiceId::new(service));
    let project = ok(ScopeValue::new("project-id"));
    let scope = AuthenticationScope::unscoped()
        .with_provider(provider)
        .with_service(service)
        .with_endpoint(origin)
        .with_tenant(project);
    Fixture {
        origin,
        scope,
        provider: ProviderService::new(provider, service, EndpointPolicy::fixed(origin)),
        policy: AuthenticationScopePolicy::new(
            Required(provider),
            Required(service),
            Required(origin),
            Forbidden,
            Forbidden,
            Required(project),
        ),
    }
}

impl<'a> Fixture<'a> {
    fn credentials(&self) -> SigningCredentials<'a> {
        ok(SigningCredentials::new(
            self.scope,
            "TESTACCESS",
            b"fixture-only",
            None,
        ))
    }

    fn prepare(
        &self,
        method: Method,
        target: &'a str,
        body: &'a [u8],
        headers: &'a [RequestHeader<'a>],
    ) -> PreparedRequest<'a> {
        let request = TransportRequest::new(method, ok(RequestTarget::new(target)))
            .with_body(body)
            .with_headers(ok(RequestHeaders::new(headers)));
        self.prepare_raw(request)
            .with_operation_id(ok(OperationId::new("signing_fixture")))
    }

    fn prepare_raw(&self, request: TransportRequest<'a>) -> PreparedRequest<'a> {
        static JSON: [MediaType<'static>; 1] = [MediaType::JSON];
        let metadata = ok(OperationMetadata::new(
            OperationImpact::Mutation,
            RequestSemantics::NonIdempotent,
            RetryEligibility::Never,
            CostIntent::NoKnownCost,
            RequestIdPolicy::Discard,
        ));
        let response = ok(ResponsePolicy::new(
            &[StatusCode::OK],
            ContentTypePolicy::Required(&JSON),
            ResponseBodyPolicy::Required,
            64,
        ));
        let raw = ok(RawResponsePolicy::new(
            64,
            128,
            ResponseMediaPolicy::Required(&JSON),
            ResponseMediaPolicy::Required(&JSON),
            &[],
            0,
        ));
        ok(PreparedRequest::new(
            request,
            self.provider,
            metadata,
            response,
            self.policy,
            raw,
            RequestBodySensitivity::Sensitive,
        ))
    }
}

fn header<'a>(head: &WireHead<'a>, name: &str) -> &'a str {
    head.headers()
        .iter()
        .find(|h| h.name().eq_ignore_ascii_case(name))
        .map(WireHeader::value)
        .unwrap_or_else(|| unreachable!("missing fixture header"))
}

fn authorization<'a>(signed: &'a SignedRequest<'_>, origin: EndpointIdentity<'_>) -> &'a str {
    let (head, _) = ok(signed.open(origin, NOW));
    header(&head, "authorization")
}

fn vector(name: &str) -> &'static str {
    include_str!("tests/vectors.txt")
        .lines()
        .filter_map(|line| line.split_once(' '))
        .find_map(|(id, value)| (id == name).then_some(value))
        .unwrap_or_else(|| unreachable!("unknown vector"))
}

#[test]
fn diagnostics_never_display_wire_or_credential_values() {
    use alloc::format;
    let site = fixture(S3, "s3");
    let headers = [ok(RequestHeader::sensitive(
        "X-Amz-Meta-Value",
        "private-value",
    ))];
    let request = site.prepare(Method::Put, "/private-key", b"private-body", &headers);
    let credentials = site.credentials();
    let share = ok(presign(request, &credentials, NOW, 30));
    let signed = ok(sign(request, &credentials, NOW));
    let (head, _) = ok(signed.open(site.origin, NOW));
    let mut stream = ok(sign_stream(
        request,
        &credentials,
        NOW,
        StreamingVariant::Signed,
        8192,
    ));
    let debug = format!(
        "{credentials:?}{signed:?}{share:?}{head:?}{:?}{stream:?}",
        head.headers()
    );
    let (_, source) = ok(stream.open(site.origin, NOW));
    assert_eq!(format!("{source:?}"), "SignedBody([redacted])");
    for token in [
        "private-value",
        "private-key",
        "private-body",
        "TESTACCESS",
        "fixture-only",
        S3,
        "Signature=",
        header(&head, "authorization"),
    ] {
        assert!(!debug.contains(token));
    }
    assert!(debug.contains("[redacted]"));
    assert_eq!(
        format!("{}", SigningError::Header),
        "invalid signed request header"
    );
}

#[test]
fn regional_policy_and_service_name_agree_for_each_official_origin() {
    for (name, service, region) in [
        ("s3.fr-par.scw.cloud", "s3", "fr-par"),
        ("s3.nl-ams.scw.cloud", "s3", "nl-ams"),
        ("s3.pl-waw.scw.cloud", "s3", "pl-waw"),
        ("s3.it-mil.scw.cloud", "s3", "it-mil"),
        (SQS, "sqs", "fr-par"),
        ("sqs.mnq.nl-ams.scaleway.com", "sqs", "nl-ams"),
        (SNS, "sns", "nl-ams"),
        ("sns.mnq.fr-par.scaleway.com", "sns", "fr-par"),
    ] {
        let mut site = fixture(name, service);
        site.provider = ProviderService::new(
            site.provider.provider_id(),
            site.provider.service_id(),
            EndpointPolicy::region_derived(ok(cloud_sdk::transport::RegionEndpoint::new(
                region,
                site.origin,
            ))),
        );
        let request = site.prepare(Method::Get, "/bucket/key", b"", &[]);
        let signed = ok(sign(request, &site.credentials(), NOW));
        assert!(
            authorization(&signed, site.origin)
                .contains(&alloc::format!("/{region}/{service}/aws4_request"))
        );
        if service == "s3" {
            let req = site.prepare(Method::Head, "/bucket/key?", b"", &[]);
            let signed = ok(presign(req, &site.credentials(), NOW, 1));
            ok(signed.with_presigned_url(NOW, |value| {
                assert!(value.contains("/bucket/key?X-Amz-Algorithm="));
            }));
            let bucket = site.prepare(Method::Get, "/bucket", b"", &[]);
            assert!(matches!(
                presign(bucket, &site.credentials(), NOW, 1),
                Err(SigningError::Unsupported)
            ));
        }
    }
}
