//! Explicit Scaleway routing and credential-destination policy.
//!
//! Select a trusted destination independently of any response, bind the
//! operation's canonical target with [`Destination::bind`], then verify the
//! transport and credential scope before releasing any credential. These
//! types select no operation, perform no I/O and grant no IAM permissions.
//!
//! ```
//! use cloud_sdk::service_id;
//! use cloud_sdk_scaleway::{
//!     endpoint::{ControlPlane, Destination},
//!     identity::{AccountScope, ApiVersion, Locality, LocalityPolicy, ProjectId, ResourceName, Zone},
//! };
//!
//! # fn main() -> Result<(), Box<dyn core::error::Error>> {
//! let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
//! let route = ControlPlane::new(
//!     service_id!("instance"), ApiVersion::V1, Locality::Zonal(Zone::FrPar1),
//!     LocalityPolicy::Zones(&[Zone::FrPar1]), // a deliberately narrow allowlist
//! )?;
//! let dst = Destination::control(route, AccountScope::Project(project))?;
//! let mut bytes = [0; 128];
//! let path = route.target(&[ResourceName::new("servers")?], None, &mut bytes)?;
//! let bound = dst.bind(path)?;
//! assert_eq!(bound.destination().identity().host(), "api.scaleway.com");
//! assert_eq!(bound.target().as_str(), "/instance/v1/zones/fr-par-1/servers");
//! # Ok(())
//! # }
//! ```

use crate::service;
use cloud_sdk::transport::{
    AcknowledgedCustomEndpoint, BoundTransport, EndpointIdentity, EndpointPolicy, EndpointScheme,
    RegionEndpoint,
};
use cloud_sdk::{ServiceId, ServiceMarker};

use crate::identity::{AccountScope, Locality, Partition, Region, ResourceId, ResourceName};

mod authentication;
mod control;
mod data;
mod error;
mod returned;
mod target;

pub use authentication::AuthenticationBinding;
pub use control::ControlPlane;
pub use data::{CockpitKind, GenerativePath, S3Address};
pub use error::EndpointError;
pub use returned::ReturnedUrl;
pub use target::BoundTarget;

/// Official management host, regardless of path locality.
pub const CONTROL_HOST: &str = "api.scaleway.com";
/// Official serverless inference host. Never an X-Auth-Token destination.
pub const GENERATIVE_HOST: &str = "api.scaleway.ai";

/// The intended credential audience, independent of the actual secret.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Audience {
    /// Control-plane X-Auth-Token.
    Control,
    /// Object Storage SigV4.
    S3,
    /// Queues SigV4.
    Sqs,
    /// Topics and Events SigV4.
    Sns,
    /// Container Registry distribution, not registry management.
    Registry,
    /// One product-token kind on one Cockpit data source.
    Cockpit(CockpitKind),
    /// Serverless Generative API bearer.
    Generative,
}

impl Audience {
    /// Returns the signing service, only for compatible SigV4 audiences.
    #[must_use]
    pub const fn signing_service(self) -> Option<&'static str> {
        match self {
            Self::S3 => Some("s3"),
            Self::Sqs => Some("sqs"),
            Self::Sns => Some("sns"),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Route<'a> {
    Control(ControlPlane),
    S3(Region, S3Address<'a>),
    Sqs(Region),
    Sns(Region),
    Registry(Region, ResourceName<'a>),
    Cockpit(Region, CockpitKind, ResourceId<'a>),
    Generative(GenerativePath),
}

impl Route<'_> {
    const fn locality(self) -> Locality {
        match self {
            Self::Control(route) => route.locality(),
            Self::S3(r, _)
            | Self::Sqs(r)
            | Self::Sns(r)
            | Self::Registry(r, _)
            | Self::Cockpit(r, ..) => Locality::Regional(r),
            Self::Generative(_) => Locality::Global,
        }
    }
}

/// A resource scope paired with exactly one endpoint and provenance.
///
/// Only the typed constructors can create an official destination. Regional
/// management operations still use a fixed host; only data-plane regions
/// select an authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Destination<'a> {
    route: Route<'a>,
    account: AccountScope<'a>,
    identity: EndpointIdentity<'a>,
    policy: EndpointPolicy<'a>,
}

impl<'a> Destination<'a> {
    /// Selects the official control plane for one already-checked route.
    pub fn control(route: ControlPlane, account: AccountScope<'a>) -> Result<Self, EndpointError> {
        Self::official(Route::Control(route), account, CONTROL_HOST)
    }

    fn official(
        route: Route<'a>,
        account: AccountScope<'a>,
        host: &'a str,
    ) -> Result<Self, EndpointError> {
        let identity = EndpointIdentity::new(EndpointScheme::Https, host, 443, "/")
            .map_err(EndpointError::InvalidIdentity)?;
        let policy = match route {
            Route::Control(_) | Route::Generative(_) => EndpointPolicy::fixed(identity),
            _ => {
                let Locality::Regional(region) = route.locality() else {
                    return Err(EndpointError::UnsupportedLocality);
                };
                let pair = RegionEndpoint::new(region.as_str(), identity)
                    .map_err(|_| EndpointError::UnsupportedLocality)?;
                EndpointPolicy::region_derived(pair)
            }
        };
        Ok(Self {
            route,
            account,
            identity,
            policy,
        })
    }

    /// Replaces only the origin with an explicitly trusted custom HTTPS origin.
    ///
    /// The operator must trust this endpoint to receive credentials. Never
    /// derive it from request, tenant or response data. Use a fresh credential
    /// binding; an official binding is not valid here. Only multi-label ASCII
    /// DNS and root bases are accepted. Provider domains are reserved.
    /// A virtual-hosted bucket must remain the first DNS label.
    pub fn with_custom_origin(
        self,
        endpoint: AcknowledgedCustomEndpoint<'a>,
    ) -> Result<Self, EndpointError> {
        let identity = endpoint.identity();
        let host = identity.host();
        if let Route::S3(_, S3Address::VirtualHosted(bucket)) = self.route
            && host.split('.').next() != Some(bucket.as_str())
        {
            return Err(EndpointError::InvalidCustomOrigin);
        }
        if identity.scheme() != EndpointScheme::Https
            || identity.base_path() != "/"
            || !dns_name(host)
            || ["scw.eu", "scw.cloud", "scaleway.com", "scaleway.ai"]
                .iter()
                .any(|suffix| {
                    host.strip_suffix(suffix)
                        .is_some_and(|s| s.is_empty() || s.ends_with('.'))
                })
        {
            return Err(EndpointError::InvalidCustomOrigin);
        }
        Ok(Self {
            identity,
            policy: EndpointPolicy::acknowledged_custom(endpoint),
            ..self
        })
    }

    /// Exact origin, effective port and root base for the neutral transport.
    #[must_use]
    pub const fn identity(self) -> EndpointIdentity<'a> {
        self.identity
    }

    /// Returns the fixed, region-derived or acknowledged-custom policy.
    #[must_use]
    pub const fn policy(self) -> EndpointPolicy<'a> {
        self.policy
    }

    /// Returns the exact account binding.
    #[must_use]
    pub const fn account(self) -> AccountScope<'a> {
        self.account
    }

    /// Returns the resource partition even for an operator-selected proxy.
    #[must_use]
    pub const fn partition(self) -> Partition {
        Partition::ScwEu
    }

    /// Returns the region, zone or global scope, not the host's geography.
    #[must_use]
    pub const fn locality(self) -> Locality {
        self.route.locality()
    }

    /// Returns the service identity for neutral prepared requests.
    #[must_use]
    pub const fn service(self) -> ServiceId {
        match self.route {
            Route::Control(route) => route.service(),
            Route::S3(..) => service::ObjectStorage::ID,
            Route::Sqs(_) => service::Queues::ID,
            Route::Sns(_) => service::Topics::ID,
            Route::Registry(..) => service::Registry::ID,
            Route::Cockpit(..) => service::Cockpit::ID,
            Route::Generative(_) => service::Generative::ID,
        }
    }

    /// Returns the credential audience without inspecting any credential.
    #[must_use]
    pub const fn audience(self) -> Audience {
        match self.route {
            Route::Control(_) => Audience::Control,
            Route::S3(..) => Audience::S3,
            Route::Sqs(_) => Audience::Sqs,
            Route::Sns(_) => Audience::Sns,
            Route::Registry(..) => Audience::Registry,
            Route::Cockpit(_, kind, _) => Audience::Cockpit(kind),
            Route::Generative(_) => Audience::Generative,
        }
    }

    /// Checks the transport's immutable identity, not its credential scope.
    pub fn verify_transport(
        self,
        transport: &(impl BoundTransport + ?Sized),
    ) -> Result<(), EndpointError> {
        let actual = transport
            .endpoint_identity()
            .map_err(EndpointError::InvalidIdentity)?;
        self.policy
            .verify(actual)
            .map_err(|_| EndpointError::DestinationMismatch)
    }
}

// Applied after neutral canonical host validation. Numeric and hexadecimal
// address forms cannot have a letters-only DNS top level.
fn dns_name(host: &str) -> bool {
    host.contains('.')
        && host
            .rsplit('.')
            .next()
            .is_some_and(|top| top.bytes().all(|b| b.is_ascii_lowercase()))
        && !host.split('.').any(|part| part.starts_with("xn--"))
}

fn written(bytes: &[u8], len: usize) -> Result<&str, EndpointError> {
    core::str::from_utf8(bytes.get(..len).ok_or(EndpointError::Capacity)?)
        .map_err(|_| EndpointError::Capacity)
}

#[cfg(test)]
mod tests;
