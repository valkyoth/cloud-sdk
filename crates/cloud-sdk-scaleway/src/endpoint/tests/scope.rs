use super::*;
use cloud_sdk::authentication::{AuthenticationScope, ScopeField, ScopeValue};

#[cfg(feature = "alloc")]
#[test]
fn endpoint_and_credential_policy_bind_the_same_account_axes() {
    use crate::identity::OrganizationId;
    let organization = valid(OrganizationId::new(OTHER));
    let project = project();
    assert_ne!(organization.as_str(), project.as_str());
    let route = valid(ControlPlane::new(
        service_id!("account"),
        ApiVersion::V3,
        Locality::Global,
        LocalityPolicy::Global,
    ));
    let dst = valid(Destination::control(
        route,
        AccountScope::OrganizationProject {
            organization,
            project,
        },
    ));
    let mut scratch = [0; 512];
    let binding = valid(dst.authentication(&mut scratch));
    let stored = valid(binding.credential_scope());
    assert_eq!(stored.authentication_policy(), binding.policy());
    valid(binding.policy().validate(stored.authentication_scope()));
    valid(stored.authentication_policy().validate(binding.scope()));
    let reversed = stored
        .with_project(valid(ScopeValue::new(organization.as_str())))
        .with_organization(valid(ScopeValue::new(project.as_str())));
    assert!(
        binding
            .policy()
            .validate(reversed.authentication_scope())
            .is_err()
    );
}

#[test]
fn transport_identity_is_checked_in_full() {
    let dst = control(Zone::FrPar1);
    assert_eq!(dst.verify_transport(&Transport(Ok(dst.identity()))), Ok(()));
    for (scheme, host, port, path) in [
        (EndpointScheme::Http, CONTROL_HOST, 443, "/"),
        (EndpointScheme::Https, CONTROL_HOST, 8443, "/"),
        (EndpointScheme::Https, CONTROL_HOST, 443, "/v1"),
        (EndpointScheme::Https, GENERATIVE_HOST, 443, "/"),
        (EndpointScheme::Https, "api.scaleway.com.invalid", 443, "/"),
    ] {
        let other = Transport(EndpointIdentity::new(scheme, host, port, path));
        assert_eq!(
            dst.verify_transport(&other),
            Err(EndpointError::DestinationMismatch)
        );
    }
    let missing = EndpointIdentityError::UnboundTransport;
    assert_eq!(
        dst.verify_transport(&Transport(Err(missing))),
        Err(EndpointError::InvalidIdentity(missing))
    );
}

#[test]
fn acknowledged_custom_still_requires_exact_canonical_https_dns() {
    let dst = control(Zone::FrPar1);
    for host in [
        "localhost",
        "127.0.0.1",
        "127.0.0.0x1",
        "0x7f000001",
        "[::1]",
        "[::ffff:127.0.0.1]",
        "xn--test.example",
        "api.scaleway.com",
        "api.scaleway.ai",
        "s3.fr-par.scw.cloud",
        "rg.it-mil.scw.eu",
        "scw.eu",
        "x.example.123",
    ] {
        let identity = valid(EndpointIdentity::new(EndpointScheme::Https, host, 443, "/"));
        let custom = AcknowledgedCustomEndpoint::new(
            identity,
            CustomEndpointAcknowledgement::trusted_operator_configuration(),
        );
        assert_eq!(
            dst.with_custom_origin(custom),
            Err(EndpointError::InvalidCustomOrigin)
        );
    }
    for host in [
        "0177.0.0.1",
        "test\u{3002}example",
        "upper.EXAMPLE",
        "bad.example.",
        "user@test.example",
    ] {
        assert!(EndpointIdentity::new(EndpointScheme::Https, host, 443, "/").is_err());
    }
    for (scheme, base) in [
        (EndpointScheme::Http, "/"),
        (EndpointScheme::Https, "/nested"),
    ] {
        let identity = valid(EndpointIdentity::new(scheme, "proxy.example", 443, base));
        let custom = AcknowledgedCustomEndpoint::new(
            identity,
            CustomEndpointAcknowledgement::trusted_operator_configuration(),
        );
        assert_eq!(
            dst.with_custom_origin(custom),
            Err(EndpointError::InvalidCustomOrigin)
        );
    }
    let configured = valid(dst.with_custom_origin(custom("proxy.example", 8443)));
    assert_eq!(
        configured.policy().kind(),
        EndpointPolicyKind::AcknowledgedCustom
    );
    assert_eq!(configured.identity().effective_port(), 8443);
    assert_eq!(configured.locality(), dst.locality());
    assert_eq!(configured.account(), dst.account());
    assert!(
        valid(ReturnedUrl::new("https://proxy.example:8443"))
            .verify_base(configured)
            .is_ok()
    );
    assert!(
        valid(ReturnedUrl::new("https://proxy.example"))
            .verify_base(configured)
            .is_err()
    );
    assert!(
        configured
            .verify_transport(&Transport(Ok(dst.identity())))
            .is_err()
    );
}

#[test]
fn exact_authentication_binding_precedes_transport_use() {
    let dst = control(Zone::FrPar1);
    let mut scratch = [0; 512];
    let auth = valid(dst.authentication(&mut scratch));
    let credential = auth.scope();
    let transport = Transport(Ok(dst.identity()));
    let request = valid(dst.bind(target("/instance/v1/zones/fr-par-1/servers")));
    assert_eq!(
        request.verify(&transport, credential, &mut [0; 128]),
        Ok(())
    );
    assert!(
        auth.verify(&transport, AuthenticationScope::unscoped())
            .is_err()
    );
    let wrong = valid(ScopeValue::new(OTHER));
    for (field, bad) in [
        (
            ScopeField::Provider,
            credential.with_provider(cloud_sdk::provider_id!("other")),
        ),
        (
            ScopeField::Service,
            credential.with_service(service_id!("registry")),
        ),
        (
            ScopeField::Endpoint,
            credential.with_endpoint(custom("other.example", 443).identity()),
        ),
        (ScopeField::Audience, credential.with_audience(wrong)),
        (ScopeField::Account, credential.with_account(wrong)),
        (ScopeField::Tenant, credential.with_tenant(wrong)),
    ] {
        let Err(EndpointError::Authentication(error)) = auth.verify(&transport, bad) else {
            unreachable!("scope mismatch must fail");
        };
        assert_eq!(error.field(), field);
    }
    let mut short = [0xa5; 4];
    assert_eq!(dst.authentication(&mut short), Err(EndpointError::Capacity));
    assert_eq!(short, [0xa5; 4]);
}

fn mismatched(expected: Destination<'_>, actual: Destination<'_>) {
    let mut bytes = [0; 512];
    let mut other = [0; 512];
    let policy = valid(expected.authentication(&mut bytes));
    let credential = valid(actual.authentication(&mut other)).scope();
    assert!(matches!(
        policy.verify(&Transport(Ok(expected.identity())), credential),
        Err(EndpointError::Authentication(_))
    ));
}

#[test]
fn credentials_cannot_cross_resources_or_audiences_even_on_shared_origins() {
    let dst = control(Zone::FrPar1);
    let other = valid(ProjectId::new(OTHER));
    mismatched(dst, control(Zone::FrPar2));
    mismatched(
        dst,
        valid(Destination::control(
            instance(Zone::FrPar1),
            AccountScope::Project(other),
        )),
    );
    mismatched(
        dst,
        valid(Destination::control(
            instance(Zone::FrPar1),
            AccountScope::Organization(valid(OrganizationId::new(PROJECT))),
        )),
    );
    let alpha = valid(ControlPlane::new(
        service_id!("instance"),
        ApiVersion::V2Alpha1,
        Locality::Zonal(Zone::FrPar1),
        LocalityPolicy::Zones(&[Zone::FrPar1]),
    ));
    mismatched(dst, valid(Destination::control(alpha, dst.account())));

    let proxy = custom("routing.example", 8443);
    let queue = valid(Destination::sqs(project(), Region::FrPar));
    let custom_queue = valid(queue.with_custom_origin(proxy));
    mismatched(custom_queue, queue);
    mismatched(
        custom_queue,
        valid(valid(Destination::sqs(project(), Region::NlAms)).with_custom_origin(proxy)),
    );
    mismatched(
        custom_queue,
        valid(valid(Destination::sns(project(), Region::FrPar)).with_custom_origin(proxy)),
    );
    mismatched(
        valid(Destination::generative(project(), GenerativePath::Project)),
        valid(Destination::generative(
            project(),
            GenerativePath::DefaultProject,
        )),
    );
    let registry = |name| {
        valid(Destination::registry(
            project(),
            Region::FrPar,
            valid(ResourceName::new(name)),
        ))
    };
    mismatched(registry("alpha"), registry("beta"));
    let s3 = |bucket| {
        valid(Destination::s3(
            project(),
            Region::FrPar,
            S3Address::Path(valid(BucketName::new(bucket))),
            &mut [],
        ))
    };
    mismatched(s3("alpha"), s3("beta"));
    let mut a = [0; 128];
    let mut b = [0; 128];
    let metrics = valid(Destination::cockpit(
        project(),
        Region::FrPar,
        CockpitKind::Metrics,
        valid(ResourceId::new(OTHER)),
        &mut a,
    ));
    let logs = valid(Destination::cockpit(
        project(),
        Region::FrPar,
        CockpitKind::Logs,
        valid(ResourceId::new(OTHER)),
        &mut b,
    ));
    mismatched(
        valid(metrics.with_custom_origin(proxy)),
        valid(logs.with_custom_origin(proxy)),
    );
}

#[test]
fn returned_urls_allow_comparison_only_and_never_rewrite_targets() {
    let dst = control(Zone::FrPar1);
    let request = valid(dst.bind(target("/instance/v1/zones/fr-par-1/servers?a=1&b=2")));
    for url in ["https://api.scaleway.com", "https://api.scaleway.com/"] {
        let link = valid(ReturnedUrl::new(url));
        assert_eq!(link.verify_base(dst), Ok(()));
        assert!(link.verify_target(request).is_err());
    }
    let link = valid(ReturnedUrl::new(
        "https://api.scaleway.com/instance/v1/zones/fr-par-1/servers?a=1&b=2",
    ));
    assert_eq!(link.verify_target(request), Ok(()));
    assert!(link.verify_base(dst).is_err());
    for candidate in [
        "https://api.scaleway.com:8443/instance/v1/zones/fr-par-1/servers?a=1&b=2",
        "https://api.scaleway.com.invalid/instance/v1/zones/fr-par-1/servers?a=1&b=2",
        "https://api.scaleway.com/instance/v1/zones/fr-par-1/servers?b=2&a=1",
        "https://api.scaleway.com/instance/v1/zones/fr-par-2/servers?a=1&b=2",
        "https://api.scaleway.com/instance/v1/zones/fr-par-1/servers?a=1&b=2&b=2",
    ] {
        assert_eq!(
            valid(ReturnedUrl::new(candidate)).verify_target(request),
            Err(EndpointError::ReturnedUrlMismatch)
        );
    }
    for bad in [
        "http://api.scaleway.com",
        "//api.scaleway.com",
        "https://api.scaleway.com:443",
        "https://api.scaleway.com:08443/",
        "https://host.example:65536/",
        "https://api.scaleway.com@other.example/",
        "https://other.example@api.scaleway.com/",
        "https://xn--test.example/",
        "https://0x7f.0x1/",
        "https://[::1]/",
        "https://127.0.0.1/",
        "https://api.scaleway.com./",
        "https://api%2Escaleway.com/",
        "https://api.scaleway.com/../",
        "https://api.scaleway.com/%252F",
        "https://api.scaleway.com//evil",
        "https://api.scaleway.com/#fragment",
        "https://api.scaleway.com/\n",
        "https://api.scaleway.com\\other.example/",
    ] {
        assert!(ReturnedUrl::new(bad).is_err());
    }
}

#[test]
fn diagnostics_do_not_disclose_identifiers_origins_or_query_data() {
    use crate::identity::{MessagingArn, Srn};
    use core::fmt::{self, Write};

    struct Output([u8; 4096], usize);
    impl Write for Output {
        fn write_str(&mut self, value: &str) -> fmt::Result {
            cloud_sdk::buffer::write_str(&mut self.0, &mut self.1, value, fmt::Error)
        }
    }

    let bucket = valid(BucketName::new("private-bucket"));
    let destination = valid(Destination::s3(
        project(),
        Region::FrPar,
        S3Address::Path(bucket),
        &mut [],
    ));
    let custom = valid(destination.with_custom_origin(custom("private-host.example", 8443)));
    let request = valid(custom.bind(target("/private-bucket/private-key?query=private-value")));
    let url = valid(ReturnedUrl::new(
        "https://private-host.example:8443/private-bucket/private-key?query=private-value",
    ));
    let srn = valid(Srn::parse(
        "srn://object.scw.eu/buckets/private-bucket/objects/private-key",
    ));
    let arn = valid(MessagingArn::parse(
        "arn:scw:sns:fr-par:project-11111111-1111-4111-8111-111111111111:private-topic",
    ));
    let mut scratch = [0; 512];
    let auth = valid(custom.authentication(&mut scratch));
    let mut output = Output([0; 4096], 0);
    assert!(
        write!(
            output,
            "{request:?} {auth:?} {url:?} {srn:?} {arn:?} {:?}",
            auth.scope()
        )
        .is_ok()
    );
    let text = valid(core::str::from_utf8(output.0.split_at(output.1).0));
    assert!(text.contains("redacted"));
    for marker in ["private-", PROJECT, "query="] {
        assert!(!text.contains(marker));
    }
}
