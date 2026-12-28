//! Public route, resource-name, locality and returned URL conformance.
use cloud_sdk::{
    service_id,
    transport::{CanonicalQuery, MAX_REQUEST_TARGET_BYTES, RequestTarget},
};
use cloud_sdk_scaleway::{
    endpoint::{ControlPlane, Destination, ReturnedUrl},
    identity::{
        AccountScope, ApiVersion, BucketName, Locality, LocalityPolicy, MessagingArn, ProjectId,
        Region, ResourceId, ResourceName, Srn, Zone,
    },
};

const PROJECT: &str = "11111111-1111-4111-8111-111111111111";
const ROOT: &str = "/instance/v1/zones/fr-par-1/";
const BASE: &str = "https://api.scaleway.com";

fn route(zone: Zone) -> ControlPlane {
    ControlPlane::new(
        service_id!("instance"),
        ApiVersion::V1,
        Locality::Zonal(zone),
        LocalityPolicy::Zones(&[zone]),
    )
    .expect("fixture route")
}

fn origin(zone: Zone) -> Destination<'static> {
    Destination::control(
        route(zone),
        AccountScope::Project(ProjectId::new(PROJECT).expect("fixture")),
    )
    .expect("control")
}

pub fn exercise(data: &[u8]) -> bool {
    let Ok(s) = core::str::from_utf8(data) else {
        return false;
    };
    for checked in [
        BucketName::new(s).map(|id| id.as_str()),
        ResourceId::new(s).map(|id| id.as_str()),
        ProjectId::new(s).map(|id| id.as_str()),
        Region::parse(s).map(|r| r.as_str()),
        Zone::parse(s).map(|z| z.as_str()),
        ApiVersion::parse(s).map(|v| v.as_str()),
    ]
    .into_iter()
    .flatten()
    {
        assert_eq!(checked, s);
    }
    let here = origin(Zone::FrPar1);
    let other = origin(Zone::FrPar2);
    let mut matched = false;
    if let Ok(arn) = MessagingArn::parse(s) {
        assert_eq!(arn.as_str(), s);
        matched = true;
    }
    if let Ok(srn) = Srn::parse(s) {
        assert_eq!(srn.as_str(), s);
        assert!(s.starts_with("srn://"));
        matched = true;
    }
    if let Ok(link) = ReturnedUrl::new(s) {
        assert_eq!(
            link.verify_base(here).is_ok(),
            matches!(s, "https://api.scaleway.com" | "https://api.scaleway.com/")
        );
        matched = link.verify_base(here).is_ok();
    }
    if let Ok(path) = RequestTarget::new(s)
        && let Ok(bound) = here.bind(path)
    {
        assert!(s.starts_with(ROOT));
        assert!(other.bind(path).is_err());
        let url = format!("{BASE}{s}");
        let link = ReturnedUrl::new(&url).expect("official route");
        assert!(link.verify_target(bound).is_ok());
        matched = true;
    }
    if let Ok(name) = ResourceName::new(s) {
        let tail = [
            ResourceName::new("servers").expect("fixed collection"),
            name,
        ];
        let query = CanonicalQuery::new("page=1").expect("page");
        let expected = format!("{ROOT}servers/{s}?page=1");
        let mut out = vec![0xa5; expected.len() + 1];
        let select = route(Zone::FrPar1);
        assert!(
            select
                .target(&tail, Some(query), &mut out[..expected.len() - 1])
                .is_err()
        );
        assert!(out.iter().all(|&b| b == 0xa5));
        if expected.len() <= MAX_REQUEST_TARGET_BYTES {
            let target = select
                .target(&tail, Some(query), &mut out)
                .expect("resource path");
            assert_eq!(target.as_str(), expected);
            assert!(here.bind(target).is_ok());
            assert!(other.bind(target).is_err());
            assert_eq!(out.last(), Some(&0xa5));
            matched = true;
        }
    }
    matched
}
