//! External public-API contract driven by check_scaleway_routes.py.
#![forbid(unsafe_code)]

use std::io::{self, Read};
use std::sync::OnceLock;

use cloud_sdk::{
    ServiceId,
    transport::{EndpointScheme, MAX_REQUEST_TARGET_BYTES, RequestTarget},
};
use cloud_sdk_scaleway::{
    endpoint::{Audience, ControlPlane, Destination, EndpointError, GenerativePath},
    identity::{
        AccountScope, ApiVersion, Locality, LocalityPolicy, OrganizationId, ProjectId, Region,
        ResourceName, Srn, Zone,
    },
};

const ID: &str = "11111111-1111-4111-8111-111111111111";
type Check = Result<(), Box<dyn std::error::Error>>;

fn route(service: &'static str, version: &str, code: &str) -> Result<ControlPlane, EndpointError> {
    let service = ServiceId::new(service).map_err(|_| EndpointError::UnsupportedServiceVersion)?;
    let version = ApiVersion::parse(version).map_err(|_| EndpointError::UnsupportedServiceVersion)?;
    if code == "global" {
        ControlPlane::new(service, version, Locality::Global, LocalityPolicy::Global)
    } else if let Ok(region) = Region::parse(code) {
        ControlPlane::new(
            service,
            version,
            Locality::Regional(region),
            LocalityPolicy::Regions(&[region]),
        )
    } else {
        let zone = Zone::parse(code).map_err(|_| EndpointError::UnsupportedLocality)?;
        ControlPlane::new(
            service,
            version,
            Locality::Zonal(zone),
            LocalityPolicy::Zones(&[zone]),
        )
    }
}

fn check_origin(destination: Destination<'_>, host: &str, audience: Audience, path: &str) -> Check {
    let identity = destination.identity();
    assert_eq!(identity.scheme(), EndpointScheme::Https);
    assert_eq!(identity.host(), host);
    assert_eq!(identity.effective_port(), 443);
    assert_eq!(identity.base_path(), "/");
    assert_eq!(destination.audience(), audience);
    assert!(destination.policy().admits(identity));
    let target = RequestTarget::new(path)?;
    let bound = destination.bind(target).map_err(|error| format!("{path}: {error}"))?;
    assert_eq!(bound.target().as_str(), path);
    Ok(())
}

fn check_control(route: ControlPlane, path: &str, project: ProjectId<'_>) -> Check {
    let account = AccountScope::OrganizationProject {
        organization: OrganizationId::new(ID)?,
        project,
    };
    let destination = Destination::control(route, account)?;
    assert_eq!(destination.locality(), route.locality());
    assert_eq!(destination.service(), route.service());
    let skip = if route.locality() == Locality::Global {
        3
    } else {
        5
    };
    let tail: Vec<_> = path
        .split('/')
        .skip(skip)
        .map(ResourceName::new)
        .collect::<Result<_, _>>()?;
    let mut buffer = [0; MAX_REQUEST_TARGET_BYTES];
    let actual = route.target(&tail, None, &mut buffer)?;
    assert_eq!(actual.as_str(), path);
    check_origin(destination, "api.scaleway.com", Audience::Control, path)
}

fn main() -> Check {
    // ServiceId borrows static service literals. Retain the single bounded
    // generated corpus for this process instead of leaking per-row strings.
    static INPUT: OnceLock<String> = OnceLock::new();
    let mut input = String::new();
    io::stdin()
        .take(8 * 1024 * 1024 + 1)
        .read_to_string(&mut input)?;
    assert!(input.len() <= 8 * 1024 * 1024);
    let project = ProjectId::new(ID)?;
    let (mut positive, mut negative, mut control, mut ai, mut srns) = (0_u32, 0_u32, 0_u32, 0_u32, 0_u32);
    for line in INPUT.get_or_init(|| input).lines() {
        let fields: Vec<_> = line.split(' ').collect();
        match fields.as_slice() {
            ["srn", name] => {
                let srn = Srn::parse(name).map_err(|error| format!("{name}: {error}"))?;
                assert_eq!(srn.as_str(), *name);
                assert_eq!(srn.partition().as_str(), "scw.eu");
                srns = srns.saturating_add(1);
            }
            ["ai", mode, path] => {
                let mode = match *mode {
                    "project" => GenerativePath::Project,
                    "default" => GenerativePath::DefaultProject,
                    _ => return Err(format!("invalid project mode: {mode}").into()),
                };
                let dst = Destination::generative(project, mode)?;
                check_origin(dst, "api.scaleway.ai", Audience::Generative, path)?;
                ai = ai.saturating_add(1);
            }
            ["control", name, version, code, path] => {
                let route =
                    route(name, version, code).map_err(|error| format!("{line}: {error}"))?;
                check_control(route, path, project)?;
                control = control.saturating_add(1);
            }
            ["allow", name, version, code] => {
                assert!(route(name, version, code).is_ok(), "{line}");
                positive = positive.saturating_add(1);
            }
            ["deny", name, version, code] => {
                assert!(route(name, version, code).is_err(), "{line}");
                negative = negative.saturating_add(1);
            }
            _ => return Err("unknown route fixture".into()),
        }
    }
    assert_eq!(
        (positive, negative, control, ai, srns),
        (194, 7014, 5572, 11, 157),
        "review source changes before accepting new inventory totals"
    );
    println!(
        "Scaleway routes: {positive} admitted, {negative} denied, {control} control paths, {ai} inference paths, {srns} SRNs"
    );
    Ok(())
}
