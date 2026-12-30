use super::*;

#[test]
fn regional_hosts_are_product_specific_including_milan() {
    for (region, s3, registry) in [
        (Region::FrPar, "s3.fr-par.scw.cloud", "rg.fr-par.scw.cloud"),
        (Region::NlAms, "s3.nl-ams.scw.cloud", "rg.nl-ams.scw.cloud"),
        (Region::PlWaw, "s3.pl-waw.scw.cloud", "rg.pl-waw.scw.cloud"),
        (Region::ItMil, "s3.it-mil.scw.cloud", "rg.it-mil.scw.eu"),
    ] {
        let root = valid(Destination::s3(
            project(),
            region,
            S3Address::Regional,
            &mut [],
        ));
        let registry_api = valid(Destination::registry(
            project(),
            region,
            valid(ResourceName::new("work")),
        ));
        assert_eq!(root.identity().host(), s3);
        assert_eq!(registry_api.identity().host(), registry);
        assert_eq!(registry_api.service(), service::Registry::ID);
        assert_eq!(registry_api.service(), service_id!("registry"));
        assert!(root.bind(target("/")).is_ok());
        assert!(root.bind(target("/bucket")).is_err());
        assert!(registry_api.bind(target("/v2/")).is_ok());
        assert!(
            registry_api
                .bind(target("/v2/work/pkg/manifests/latest"))
                .is_ok()
        );
        for path in ["/v2/worker/pkg/manifests/latest", "/other", "/v1/work"] {
            assert!(registry_api.bind(target(path)).is_err());
        }
        for destination in [root, registry_api] {
            let EndpointPolicy::RegionDerived(pair) = destination.policy() else {
                unreachable!("expected a regional policy");
            };
            assert_eq!(pair.region(), region.as_str());
            assert_eq!(pair.identity(), destination.identity());
            assert_eq!(destination.identity().effective_port(), 443);
            assert_eq!(destination.identity().scheme(), EndpointScheme::Https);
            assert_eq!(destination.identity().base_path(), "/");
        }
    }
}

#[test]
fn s3_bucket_addressing_rejects_host_and_path_substitution() {
    let bucket = valid(BucketName::new("logs.2026"));
    let address = S3Address::VirtualHosted(bucket);
    let mut scratch = [0xa5; 128];
    assert_eq!(
        Destination::s3(project(), Region::FrPar, address, &mut scratch),
        Err(EndpointError::InvalidAddress)
    );
    let path = valid(Destination::s3(
        project(),
        Region::FrPar,
        S3Address::Path(bucket),
        &mut [],
    ));
    assert!(path.bind(target("/logs.2026/object")).is_ok());
    assert!(path.bind(target("/logs.20260/object")).is_err());
    let virtual_host = S3Address::VirtualHosted(valid(BucketName::new("archive")));
    assert_eq!(
        Destination::s3(
            project(),
            Region::NlAms,
            virtual_host,
            scratch.split_at_mut(4).0
        ),
        Err(EndpointError::Capacity)
    );
    assert_eq!(scratch, [0xa5; 128]);
    let host = valid(Destination::s3(
        project(),
        Region::NlAms,
        virtual_host,
        &mut scratch,
    ));
    assert_eq!(host.identity().host(), "archive.s3.nl-ams.scw.cloud");
    assert_eq!(host.audience().signing_service(), Some("s3"));
    assert!(
        host.with_custom_origin(custom("archive.proxy.example", 8443))
            .is_ok()
    );
    for changed in [
        "proxy.example",
        "other.proxy.example",
        "archives.proxy.example",
    ] {
        assert_eq!(
            host.with_custom_origin(custom(changed, 8443)),
            Err(EndpointError::InvalidCustomOrigin)
        );
    }
    let bound = valid(host.bind(target("/keys/file%20name?versionId=x")));
    assert!(
        valid(ReturnedUrl::new(
            "https://archive.s3.nl-ams.scw.cloud/keys/file%20name?versionId=x"
        ))
        .verify_target(bound)
        .is_ok()
    );
    assert!(
        valid(ReturnedUrl::new(
            "https://other.s3.nl-ams.scw.cloud/keys/file%20name?versionId=x"
        ))
        .verify_target(bound)
        .is_err()
    );
}

#[test]
fn messaging_selects_service_region_project_and_queue() {
    for (region, queues, topics) in [
        (
            Region::FrPar,
            "sqs.mnq.fr-par.scaleway.com",
            "sns.mnq.fr-par.scaleway.com",
        ),
        (
            Region::NlAms,
            "sqs.mnq.nl-ams.scaleway.com",
            "sns.mnq.nl-ams.scaleway.com",
        ),
    ] {
        let sqs = valid(Destination::sqs(project(), region));
        let sns = valid(Destination::sns(project(), region));
        assert_eq!(sqs.identity().host(), queues);
        assert_eq!(sns.identity().host(), topics);
        assert_eq!(sqs.audience().signing_service(), Some("sqs"));
        assert_eq!(sns.audience().signing_service(), Some("sns"));
        assert!(sqs.bind(target("/")).is_ok());
        assert!(sns.bind(target("/")).is_ok());
        for dst in [sqs, sns] {
            assert_eq!(
                dst.bind(target("/?project_id=22222222-2222-4222-8222-222222222222")),
                Err(EndpointError::AccountMismatch)
            );
        }
        let queue = target("/project-11111111-1111-4111-8111-111111111111/orders.fifo");
        assert!(sqs.bind(queue).is_ok());
        assert!(sns.bind(queue).is_err());
        assert_eq!(
            sqs.bind(target(
                "/project-22222222-2222-4222-8222-222222222222/orders.fifo"
            )),
            Err(EndpointError::AccountMismatch)
        );
        assert!(
            sqs.bind(target(
                "/project-11111111-1111-4111-8111-111111111111/orders/other"
            ))
            .is_err()
        );
        assert!(
            sqs.bind(target(
                "/project-11111111-1111-4111-8111-111111111111/.fifo"
            ))
            .is_err()
        );
    }
    for region in [Region::PlWaw, Region::ItMil] {
        assert_eq!(
            Destination::sqs(project(), region),
            Err(EndpointError::UnsupportedLocality)
        );
        assert_eq!(
            Destination::sns(project(), region),
            Err(EndpointError::UnsupportedLocality)
        );
    }
}

#[test]
fn returned_queue_must_match_the_independent_expectation() {
    let sqs = valid(Destination::sqs(project(), Region::FrPar));
    let mut output = [0; 128];
    let name = valid(ResourceName::new("orders.fifo"));
    let expected = valid(sqs.queue_target(name, &mut output));
    assert_eq!(
        expected.target().as_str(),
        "/project-11111111-1111-4111-8111-111111111111/orders.fifo"
    );
    let exact = "https://sqs.mnq.fr-par.scaleway.com/project-11111111-1111-4111-8111-111111111111/orders.fifo";
    assert!(
        valid(ReturnedUrl::new(exact))
            .verify_target(expected)
            .is_ok()
    );
    for wrong in [
        "https://sqs.mnq.fr-par.scaleway.com/project-11111111-1111-4111-8111-111111111111/other.fifo",
        "https://sqs.mnq.fr-par.scaleway.com/project-22222222-2222-4222-8222-222222222222/orders.fifo",
        "https://sqs.mnq.nl-ams.scaleway.com/project-11111111-1111-4111-8111-111111111111/orders.fifo",
    ] {
        assert!(
            valid(ReturnedUrl::new(wrong))
                .verify_target(expected)
                .is_err()
        );
    }
    assert!(
        sqs.bind(target("/11111111-1111-4111-8111-111111111111/orders.fifo"))
            .is_err()
    );
    assert!(
        valid(Destination::sns(project(), Region::FrPar))
            .queue_target(name, &mut output)
            .is_err()
    );
}

#[test]
fn cockpit_distinguishes_data_source_and_kind() {
    let source = valid(ResourceId::new(OTHER));
    for (kind, host, path) in [
        (
            CockpitKind::Metrics,
            "22222222-2222-4222-8222-222222222222.metrics.cockpit.pl-waw.scw.cloud",
            "/prometheus/api/v1/query",
        ),
        (
            CockpitKind::Logs,
            "22222222-2222-4222-8222-222222222222.logs.cockpit.pl-waw.scw.cloud",
            "/loki/api/v1/push",
        ),
        (
            CockpitKind::Traces,
            "22222222-2222-4222-8222-222222222222.traces.cockpit.pl-waw.scw.cloud",
            "/api/v2/search/tag/service.name/values",
        ),
        (
            CockpitKind::AlertManager,
            "22222222-2222-4222-8222-222222222222.alertmanager.cockpit.pl-waw.scw.cloud",
            "/alertmanager/api/v2/alerts",
        ),
    ] {
        let mut bytes = [0; 128];
        assert_eq!(
            Destination::cockpit(project(), Region::ItMil, kind, source, &mut bytes),
            Err(EndpointError::UnsupportedLocality)
        );
        let destination = valid(Destination::cockpit(
            project(),
            Region::PlWaw,
            kind,
            source,
            &mut bytes,
        ));
        assert_eq!(destination.identity().host(), host);
        assert_eq!(destination.audience(), Audience::Cockpit(kind));
        assert_eq!(destination.audience().signing_service(), None);
        assert!(destination.bind(target(path)).is_ok());
        assert!(destination.bind(target("/unlisted")).is_err());
        assert_eq!(
            destination.bind(target("/otlp/v1/traces")).is_ok(),
            kind == CockpitKind::Traces
        );
        let wrong = valid(ReturnedUrl::new(
            "https://11111111-1111-4111-8111-111111111111.metrics.cockpit.pl-waw.scw.cloud",
        ));
        assert_eq!(
            wrong.verify_base(destination),
            Err(EndpointError::ReturnedUrlMismatch)
        );
    }
}

#[test]
fn generative_paths_never_fall_back_to_another_project() {
    let explicit = valid(Destination::generative(project(), GenerativePath::Project));
    let default = valid(Destination::generative(
        project(),
        GenerativePath::DefaultProject,
    ));
    assert_eq!(explicit.identity().host(), "api.scaleway.ai");
    assert_eq!(explicit.policy().kind(), EndpointPolicyKind::Fixed);
    assert_eq!(explicit.locality(), Locality::Global);
    assert_eq!(explicit.audience(), Audience::Generative);
    assert!(default.bind(target("/v1/models")).is_ok());
    assert!(default.bind(target("/v1/chat/completions")).is_ok());
    assert!(explicit.bind(target("/v1/chat/completions")).is_err());
    let path = target("/11111111-1111-4111-8111-111111111111/v1/batches/batch-1/cancel");
    assert!(explicit.bind(path).is_ok());
    assert!(default.bind(path).is_err());
    for path in [
        "/22222222-2222-4222-8222-222222222222/v1/chat/completions",
        "/11111111-1111-4111-8111-111111111111/v1/models",
        "/11111111-1111-4111-8111-111111111111/v1/batches/one/two",
        "/11111111-1111-4111-8111-111111111111/v1/unknown",
        "/11111111-1111-4111-8111-1111111111110/v1/chat/completions",
    ] {
        assert!(explicit.bind(target(path)).is_err());
    }
}

#[test]
fn messaging_arns_are_bound_to_product_project_and_region() {
    use crate::identity::{MessagingArn, MessagingResource};
    let queue = valid(MessagingArn::parse(
        "arn:scw:sqs:fr-par:project-11111111-1111-4111-8111-111111111111:orders.fifo",
    ));
    let topic = valid(MessagingArn::parse(
        "arn:scw:sns:fr-par:project-11111111-1111-4111-8111-111111111111:events",
    ));
    let subscription = valid(MessagingArn::parse(
        "arn:scw:sns:fr-par:project-11111111-1111-4111-8111-111111111111:events:22222222-2222-4222-8222-222222222222",
    ));
    assert_eq!(
        subscription.resource(),
        MessagingResource::Subscription {
            topic: valid(ResourceName::new("events")),
            id: valid(ResourceId::new(OTHER)),
        }
    );
    let queues = valid(Destination::sqs(project(), Region::FrPar));
    let topics = valid(Destination::sns(project(), Region::FrPar));
    assert!(queues.verify_messaging_scope(queue).is_ok());
    assert!(topics.verify_messaging_scope(topic).is_ok());
    assert!(topics.verify_messaging_scope(subscription).is_ok());
    assert_eq!(
        topics.verify_messaging_scope(queue),
        Err(EndpointError::RouteMismatch)
    );
    let other = valid(Destination::sqs(
        valid(ProjectId::new(OTHER)),
        Region::FrPar,
    ));
    assert_eq!(
        other.verify_messaging_scope(queue),
        Err(EndpointError::AccountMismatch)
    );
    let different = valid(Destination::sqs(project(), Region::NlAms));
    assert_eq!(
        different.verify_messaging_scope(queue),
        Err(EndpointError::RouteMismatch)
    );
    for arn in [
        "arn:aws:sqs:fr-par:project-11111111-1111-4111-8111-111111111111:orders",
        "arn:scw:sqs:it-mil:project-11111111-1111-4111-8111-111111111111:orders",
        "arn:scw:sns:fr-par:11111111-1111-4111-8111-111111111111:events",
        "arn:scw:sqs:fr-par:project-11111111-1111-4111-8111-111111111111:orders:extra",
        "arn:scw:sns:fr-par:project-11111111-1111-4111-8111-111111111111:events/other",
        "arn:scw:sns:fr-par:project-11111111-1111-4111-8111-111111111111:events:22222222-2222-4222-8222-222222222222:",
    ] {
        assert!(MessagingArn::parse(arn).is_err());
    }
}
