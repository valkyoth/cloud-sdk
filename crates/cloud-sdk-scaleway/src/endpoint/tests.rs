use super::*;
use crate::identity::{ApiVersion, BucketName, LocalityPolicy, OrganizationId, ProjectId, Zone};
use cloud_sdk::{
    service_id,
    transport::{
        CanonicalQuery, CustomEndpointAcknowledgement, EndpointIdentityError, EndpointPolicyKind,
        MAX_REQUEST_TARGET_BYTES, RequestTarget,
    },
};

mod data;
mod scope;

const PROJECT: &str = "11111111-1111-4111-8111-111111111111";
const OTHER: &str = "22222222-2222-4222-8222-222222222222";

#[track_caller]
fn valid<T, E: core::fmt::Debug>(value: Result<T, E>) -> T {
    value.unwrap_or_else(|e| unreachable!("fixture construction failed: {e:?}"))
}

fn project() -> ProjectId<'static> {
    valid(ProjectId::new(PROJECT))
}

fn instance(zone: Zone) -> ControlPlane {
    valid(ControlPlane::new(
        service_id!("instance"),
        ApiVersion::V1,
        Locality::Zonal(zone),
        LocalityPolicy::Zones(&[zone]),
    ))
}

fn control(zone: Zone) -> Destination<'static> {
    valid(Destination::control(
        instance(zone),
        AccountScope::Project(project()),
    ))
}

fn target(value: &str) -> RequestTarget<'_> {
    valid(RequestTarget::new(value))
}

struct Transport<'a>(Result<EndpointIdentity<'a>, EndpointIdentityError>);

impl BoundTransport for Transport<'_> {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        self.0
    }
}

fn custom(host: &str, port: u16) -> AcknowledgedCustomEndpoint<'_> {
    AcknowledgedCustomEndpoint::new(
        valid(EndpointIdentity::new(
            EndpointScheme::Https,
            host,
            port,
            "/",
        )),
        CustomEndpointAcknowledgement::trusted_operator_configuration(),
    )
}

#[test]
fn management_localities_share_one_fixed_origin_but_not_paths() {
    let routes = [
        (
            instance(Zone::FrPar1),
            "servers",
            "/instance/v1/zones/fr-par-1/servers?page=1",
        ),
        (
            valid(ControlPlane::new(
                service_id!("k8s"),
                ApiVersion::V1,
                Locality::Regional(Region::ItMil),
                LocalityPolicy::Regions(&[Region::ItMil]),
            )),
            "clusters",
            "/k8s/v1/regions/it-mil/clusters?page=1",
        ),
        (
            valid(ControlPlane::new(
                service_id!("iam"),
                ApiVersion::V1Alpha1,
                Locality::Global,
                LocalityPolicy::Global,
            )),
            "users",
            "/iam/v1alpha1/users?page=1",
        ),
    ];
    for (route, collection, expected) in routes {
        let destination = valid(Destination::control(
            route,
            AccountScope::Project(project()),
        ));
        assert_eq!(destination.identity().host(), "api.scaleway.com");
        assert_eq!(destination.identity().base_path(), "/");
        assert_eq!(destination.policy().kind(), EndpointPolicyKind::Fixed);
        let mut bytes = [0; 128];
        let tail = [valid(ResourceName::new(collection))];
        let actual = valid(route.target(
            &tail,
            Some(valid(CanonicalQuery::new("page=1"))),
            &mut bytes,
        ));
        assert_eq!(actual.as_str(), expected);
        assert_eq!(valid(destination.bind(actual)).target(), target(expected));
        for (_, _, candidate) in routes {
            assert_eq!(
                destination.bind(target(candidate)).is_ok(),
                candidate == expected
            );
        }
    }
}

#[test]
fn narrower_operation_policy_and_service_versions_are_both_mandatory() {
    let apple = service_id!("apple-silicon");
    for (zone, allowed) in [(Zone::FrPar1, Zone::FrPar3), (Zone::ItMil1, Zone::ItMil1)] {
        assert_eq!(
            ControlPlane::new(
                apple,
                ApiVersion::V1Alpha1,
                Locality::Zonal(zone),
                LocalityPolicy::Zones(&[allowed])
            ),
            Err(EndpointError::UnsupportedLocality)
        );
    }
    for (service, version) in [
        (apple, ApiVersion::V1),
        (service_id!("instance"), ApiVersion::V3),
        (service_id!("generative-apis"), ApiVersion::V2),
        (service_id!("test"), ApiVersion::V1),
    ] {
        assert_eq!(
            ControlPlane::new(service, version, Locality::Global, LocalityPolicy::Global),
            Err(EndpointError::UnsupportedServiceVersion)
        );
    }
    let milan = |version| {
        ControlPlane::new(
            service_id!("containers"),
            version,
            Locality::Regional(Region::ItMil),
            LocalityPolicy::Regions(&[Region::ItMil]),
        )
    };
    assert!(milan(ApiVersion::V1).is_ok());
    assert_eq!(
        milan(ApiVersion::V1Beta1),
        Err(EndpointError::UnsupportedLocality)
    );
}

#[test]
fn control_paths_and_queries_cannot_replace_the_scope() {
    let destination = control(Zone::FrPar1);
    for path in [
        "/instance/v1/zones/fr-par-10/servers",
        "/instance/v1/regions/fr-par/servers",
        "/instance/v2alpha1/zones/fr-par-1/servers",
        "/instance/v1/zones/fr-par-1",
        "/instance/v1/zones/fr-par-1/regions/nl-ams",
        "/instance/v1/zones/fr-par-1/servers?project_id",
        "/instance/v1/zones/fr-par-1/servers?project=22222222-2222-4222-8222-222222222222",
        "/instance/v1/zones/fr-par-1/servers?organization_id=11111111-1111-4111-8111-111111111111",
        "/instance/v1/zones/fr-par-1/servers?project=11111111-1111-4111-8111-111111111111&project_id=11111111-1111-4111-8111-111111111111",
    ] {
        assert!(destination.bind(target(path)).is_err());
    }
    for path in [
        "/instance/v1/zones/fr-par-1%2Fservers",
        "/instance/v1/../servers",
        "//example.com",
        "/instance/v1/zones/fr-par-1/%252F",
        "/%2E%2E",
        "/%5C",
    ] {
        assert!(RequestTarget::new(path).is_err());
    }
    assert!(destination.bind(target("/instance/v1/zones/fr-par-1/servers?project_id=11111111-1111-4111-8111-111111111111")).is_ok());
}

#[test]
fn project_and_organization_path_roles_are_enforced() {
    let both = AccountScope::OrganizationProject {
        organization: valid(OrganizationId::new(OTHER)),
        project: project(),
    };
    let account = valid(Destination::control(
        valid(ControlPlane::new(
            service_id!("account"),
            ApiVersion::V3,
            Locality::Global,
            LocalityPolicy::Global,
        )),
        both,
    ));
    assert!(
        account
            .bind(target(
                "/account/v3/projects/11111111-1111-4111-8111-111111111111"
            ))
            .is_ok()
    );
    assert_eq!(
        account.bind(target(
            "/account/v3/projects/22222222-2222-4222-8222-222222222222/delete-with-resources"
        )),
        Err(EndpointError::AccountMismatch)
    );
    let iam = valid(Destination::control(
        valid(ControlPlane::new(
            service_id!("iam"),
            ApiVersion::V1Alpha1,
            Locality::Global,
            LocalityPolicy::Global,
        )),
        both,
    ));
    assert!(
        iam.bind(target(
            "/iam/v1alpha1/organizations/22222222-2222-4222-8222-222222222222/alias"
        ))
        .is_ok()
    );
    assert_eq!(
        iam.bind(target(
            "/iam/v1alpha1/organizations/11111111-1111-4111-8111-111111111111"
        )),
        Err(EndpointError::AccountMismatch)
    );
    assert_eq!(
        iam.bind(target("/iam/v1alpha1/zones/fr-par-1/users")),
        Err(EndpointError::RouteMismatch)
    );
}

#[test]
fn target_limits_are_exact_and_atomic() {
    const PREFIX: &str = "/instance/v1/zones/fr-par-1/servers?";
    const MAX_QUERY: usize = MAX_REQUEST_TARGET_BYTES - PREFIX.len();
    let route = instance(Zone::FrPar1);
    let tail = [valid(ResourceName::new("servers"))];
    let mut buffer = [0xa5; MAX_REQUEST_TARGET_BYTES];
    let input = [b'a'; MAX_QUERY + 1];
    let query = valid(CanonicalQuery::new(valid(core::str::from_utf8(&input))));
    assert_eq!(
        route.target(&tail, Some(query), &mut buffer),
        Err(EndpointError::Capacity)
    );
    assert_eq!(buffer, [0xa5; MAX_REQUEST_TARGET_BYTES]);
    let query = valid(CanonicalQuery::new(valid(core::str::from_utf8(
        input.split_at(MAX_QUERY).0,
    ))));
    let (short, _) = buffer.split_at_mut(MAX_REQUEST_TARGET_BYTES - 1);
    assert_eq!(
        route.target(&tail, Some(query), short),
        Err(EndpointError::Capacity)
    );
    assert_eq!(buffer, [0xa5; MAX_REQUEST_TARGET_BYTES]);
    let full = valid(route.target(&tail, Some(query), &mut buffer));
    assert_eq!(full.len(), MAX_REQUEST_TARGET_BYTES);
    assert!(full.as_str().starts_with(PREFIX));
    assert!(control(Zone::FrPar1).bind(full).is_ok());
    assert_eq!(
        route.target(&[], None, &mut buffer),
        Err(EndpointError::RouteMismatch)
    );
    let reserved = [valid(ResourceName::new("zones"))];
    assert_eq!(
        route.target(&reserved, None, &mut buffer),
        Err(EndpointError::RouteMismatch)
    );
}

#[test]
fn december_catalog_keeps_versions_and_localities_separate() {
    use ApiVersion::*;
    let search = valid(ControlPlane::new(
        service_id!("search"),
        V1Alpha1,
        Locality::Global,
        LocalityPolicy::Global,
    ));
    let account = AccountScope::Project(project());
    let control = valid(Destination::control(search, account));
    assert!(control.bind(target("/search/v1alpha1/resources")).is_ok());
    let orchestration = |region| {
        ControlPlane::new(
            service_id!("data-orchestrator"),
            V1Alpha2,
            Locality::Regional(region),
            LocalityPolicy::Regions(&[region]),
        )
    };
    let paris = valid(Destination::control(
        valid(orchestration(Region::FrPar)),
        account,
    ));
    assert!(
        paris
            .bind(target(
                "/data-orchestrator/v1alpha2/regions/fr-par/workflow-runs"
            ))
            .is_ok()
    );
    assert_eq!(
        orchestration(Region::NlAms),
        Err(EndpointError::UnsupportedLocality)
    );
    for service in [service_id!("cockpit"), service_id!("registry")] {
        assert!(
            ControlPlane::new(
                service,
                V1,
                Locality::Regional(Region::ItMil),
                LocalityPolicy::Regions(&[Region::ItMil])
            )
            .is_ok()
        );
    }
    for zone in [Zone::ItMil2, Zone::ItMil3] {
        let zonal = |service, version| {
            ControlPlane::new(
                service,
                version,
                Locality::Zonal(zone),
                LocalityPolicy::Zones(&[zone]),
            )
        };
        assert_eq!(
            zonal(service_id!("instance"), V1),
            Err(EndpointError::UnsupportedLocality)
        );
        assert_eq!(
            zonal(service_id!("vpc-gw"), V2),
            Err(EndpointError::UnsupportedLocality)
        );
        for (service, version) in [
            (service_id!("instance"), V2Alpha1),
            (service_id!("block"), V1),
            (service_id!("block"), V1Alpha1),
            (service_id!("autoscaling"), V1Alpha2),
        ] {
            assert!(zonal(service, version).is_ok());
        }
    }
}

#[test]
fn consumption_limits_are_not_serverless_inference() {
    let route = valid(ControlPlane::new(
        service_id!("generative-apis"),
        ApiVersion::V1,
        Locality::Global,
        LocalityPolicy::Global,
    ));
    let limits = valid(Destination::control(
        route,
        AccountScope::Project(project()),
    ));
    let ai = valid(Destination::generative(
        project(),
        GenerativePath::DefaultProject,
    ));
    assert_eq!(limits.service(), ai.service());
    assert_eq!(ai.service(), service::Generative::ID);
    assert_eq!(limits.identity().host(), "api.scaleway.com");
    assert_eq!(limits.audience(), Audience::Control);
    assert_eq!(ai.identity().host(), "api.scaleway.ai");
    assert_eq!(ai.audience(), Audience::Generative);
    let mut bytes = [0; 128];
    let path = valid(route.target(
        &[valid(ResourceName::new("consumption-limits"))],
        None,
        &mut bytes,
    ));
    assert_eq!(path.as_str(), "/generative-apis/v1/consumption-limits");
    assert!(limits.bind(path).is_ok());
    assert!(ai.bind(path).is_err());
    for wrong in [
        "/generative-apis/v1/consumption-limits/other",
        "/generative-apis/v1/models",
        "/v1/chat/completions",
    ] {
        assert_eq!(
            limits.bind(target(wrong)),
            Err(EndpointError::RouteMismatch)
        );
    }
    assert!(
        route
            .target(&[valid(ResourceName::new("models"))], None, &mut bytes)
            .is_err()
    );

    let proxy = custom("routing.example", 8443);
    let control = valid(limits.with_custom_origin(proxy));
    let inference = valid(ai.with_custom_origin(proxy));
    let mut a = [0; 128];
    let mut b = [0; 128];
    let policy = valid(control.authentication(&mut a)).policy();
    let scope = valid(inference.authentication(&mut b)).scope();
    assert!(policy.validate(scope).is_err());
}
