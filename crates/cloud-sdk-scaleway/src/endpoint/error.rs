use cloud_sdk::authentication::{AuthenticationScopeError, ScopeValueError};
use cloud_sdk::transport::{EndpointIdentityError, RequestTargetError};
use core::fmt;

/// Redacted routing and credential admission failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EndpointError {
    /// Unreviewed service or service/version combination.
    UnsupportedServiceVersion,
    /// The selected locality is not available for this route.
    UnsupportedLocality,
    /// An addressing mode, bucket or namespace is invalid for this service.
    InvalidAddress,
    /// A custom origin is outside provider policy.
    InvalidCustomOrigin,
    /// The transport or constructed endpoint identity is invalid.
    InvalidIdentity(EndpointIdentityError),
    /// A transport changed scheme, host, port or base path.
    DestinationMismatch,
    /// Insufficient output or a derived value exceeds its neutral SDK limit.
    Capacity,
    /// The neutral SDK rejected a constructed target.
    InvalidTarget(RequestTargetError),
    /// The target does not belong to the selected service, version or locality.
    RouteMismatch,
    /// An explicit project or organization disagrees with the destination.
    AccountMismatch,
    /// An untrusted URL is invalid or differs from the independent expectation.
    ReturnedUrlMismatch,
    /// A derived neutral credential scope value failed validation.
    InvalidScope(ScopeValueError),
    /// The credential's scope differs from the required scope.
    Authentication(AuthenticationScopeError),
}

impl fmt::Display for EndpointError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnsupportedServiceVersion => "unsupported Scaleway service or version",
            Self::UnsupportedLocality => "unsupported Scaleway route locality",
            Self::InvalidAddress => "invalid Scaleway service address",
            Self::InvalidCustomOrigin => "custom origin is not admitted",
            Self::InvalidIdentity(_) => "invalid Scaleway endpoint identity",
            Self::DestinationMismatch => "transport destination mismatch",
            Self::Capacity => "Scaleway routing output exceeds capacity",
            Self::InvalidTarget(_) => "invalid Scaleway request target",
            Self::RouteMismatch => "request target does not match route",
            Self::AccountMismatch => "request account scope mismatch",
            Self::ReturnedUrlMismatch => "untrusted Scaleway URL mismatch",
            Self::InvalidScope(_) => "invalid Scaleway credential scope",
            Self::Authentication(_) => "credential scope mismatch",
        })
    }
}

impl core::error::Error for EndpointError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::InvalidIdentity(error) => Some(error),
            Self::InvalidTarget(error) => Some(error),
            Self::InvalidScope(error) => Some(error),
            Self::Authentication(error) => Some(error),
            _ => None,
        }
    }
}
