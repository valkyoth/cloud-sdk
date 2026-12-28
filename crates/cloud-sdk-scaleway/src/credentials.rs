//! Protected Scaleway credential families and generation-scoped dispatch.
//!
//! A single [`Credentials`] owner rotates material. [`CredentialSnapshot`]s
//! can cross task boundaries but never select a new scope or follow a rotation.
//! The transport must derive the expected [`CredentialScope`] independently
//! from the prepared operation and its actual bound HTTPS destination.
//! No clock, credential discovery, refresh, request or retry is implicit.
//!
//! ```
//! use cloud_sdk::authentication::{CredentialLifetime, CredentialTimestamp, ScopeValue};
//! use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};
//! use cloud_sdk_scaleway::credentials::{CredentialScope, Credentials, XAuthToken};
//!
//! # fn main() -> Result<(), Box<dyn core::error::Error>> {
//! let endpoint = EndpointIdentity::new(EndpointScheme::Https, "api.scaleway.com", 443, "/")?;
//! let scope = CredentialScope::new(
//!     cloud_sdk::service_id!("account"), endpoint, ScopeValue::new("control-plane")?,
//! )?;
//! let now = CredentialTimestamp::from_seconds(10);
//! let lifetime = CredentialLifetime::from_expires_in(now, 60, 10)?;
//! let mut source = *b"local-fixture";
//! let token = XAuthToken::from_mut_bytes(&mut source)?;
//! assert!(source.iter().all(|byte| *byte == 0));
//! let mut owner = Credentials::new(scope, token, Some(lifetime), now)?;
//! let snapshot = owner.snapshot(scope, now)?;
//! let dispatch = snapshot.reserve_dispatch(scope, now)?;
//! // No request was sent in this example.
//! dispatch.complete();
//! snapshot.revoke()?;
//! assert!(owner.snapshot(scope, now).is_err());
//! let mut next = *b"next-fixture";
//! owner.rotate(XAuthToken::from_mut_bytes(&mut next)?, Some(lifetime), now)?;
//! assert!(snapshot.reserve_dispatch(scope, now).is_err());
//! # Ok(())
//! # }
//! ```

mod lifecycle;
mod material;
mod scope;
mod validity;

pub use lifecycle::{CredentialDispatch, CredentialSnapshot, Credentials};
pub use material::{
    AccessKeyPair, BearerToken, CredentialMaterial, MAX_ONE_TIME_SECRET_BYTES,
    MAX_SECRET_KEY_BYTES, MAX_TOKEN_BYTES, OneTimeSecret, ProductToken, XAuthToken,
};
pub use scope::CredentialScope;

use cloud_sdk::authentication::{AuthenticationScopeError, CredentialAttemptError};
use core::fmt;

/// Payload-free failure during ingestion, admission or rotation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CredentialError {
    /// A required value was empty.
    Empty,
    /// A local byte bound was exceeded.
    TooLong,
    /// A value violated its credential family's lexical profile.
    InvalidByte,
    /// Protected byte storage could not be allocated.
    Allocation,
    /// The chosen endpoint is not HTTPS.
    InsecureEndpoint,
    /// A required destination or operation binding differed.
    Scope(AuthenticationScopeError),
    /// The generation was closed, stale, busy or otherwise inadmissible.
    Attempt(CredentialAttemptError),
    /// An expiring credential was observed with a regressing clock.
    ClockRollback,
    /// The exclusive deadline was reached.
    Expired,
    /// Rotation cannot switch between static and expiring credentials.
    LifetimeModeChanged,
    /// This dispatch already handed material to the adapter.
    AlreadyPrepared,
}

impl From<CredentialAttemptError> for CredentialError {
    fn from(error: CredentialAttemptError) -> Self {
        Self::Attempt(error)
    }
}

impl fmt::Display for CredentialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "Scaleway credential field is empty",
            Self::TooLong => "Scaleway credential field exceeds the byte limit",
            Self::InvalidByte => "invalid Scaleway credential field",
            Self::Allocation => "Scaleway protected allocation failed",
            Self::InsecureEndpoint => "Scaleway credentials require HTTPS",
            Self::Scope(error) => return error.fmt(f),
            Self::Attempt(error) => return error.fmt(f),
            Self::ClockRollback => "Scaleway credential clock rolled back",
            Self::Expired => "Scaleway credential expired",
            Self::LifetimeModeChanged => "Scaleway credential lifetime mode changed",
            Self::AlreadyPrepared => "Scaleway credential dispatch already prepared",
        })
    }
}

impl core::error::Error for CredentialError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Scope(error) => Some(error),
            Self::Attempt(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
