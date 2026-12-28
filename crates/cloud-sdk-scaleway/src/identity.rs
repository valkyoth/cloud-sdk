//! Provider identity and explicit wire versions.

use cloud_sdk::{ProviderId, ProviderMarker, provider_id};

mod version;

pub use version::{ApiVersion, ReleaseTrack};

/// Canonical neutral SDK namespace.
pub const SCALEWAY_PROVIDER_ID: ProviderId = provider_id!("scaleway");

/// Scaleway provider marker for service implementations.
pub enum Scaleway {}

impl ProviderMarker for Scaleway {
    const ID: ProviderId = SCALEWAY_PROVIDER_ID;
}

/// An API version is not in the Scaleway inventory.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IdentityError {
    /// Unknown version, including non-canonical spelling.
    UnknownVersion,
}

impl core::fmt::Display for IdentityError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("unknown Scaleway API version")
    }
}

impl core::error::Error for IdentityError {}
