//! Canonical Scaleway resource identifiers, locality and API versions.
//!
//! These types carry identity, not proof of ownership or authorization. In
//! particular, a resource name is never an HTTP authority or an operation.

use cloud_sdk::{ProviderId, ProviderMarker, provider_id};
use core::fmt;

mod ids;
mod locality;
mod messaging;
mod srn;
mod version;

pub use ids::{AccountScope, BucketName, OrganizationId, ProjectId, ResourceId, ResourceName};
pub use locality::{Locality, LocalityPolicy, Region, Zone};
pub(crate) use messaging::valid_messaging_name;
pub use messaging::{MessagingArn, MessagingPermissions, MessagingResource};
pub use srn::{MAX_SRN_BYTES, Partition, Srn};
pub use version::{ApiVersion, ReleaseTrack};

/// Canonical neutral SDK namespace.
pub const SCALEWAY_PROVIDER_ID: ProviderId = provider_id!("scaleway");

/// Scaleway provider marker for service implementations.
pub enum Scaleway {}

impl ProviderMarker for Scaleway {
    const ID: ProviderId = SCALEWAY_PROVIDER_ID;
}

/// Payload-free error validating a resource or route identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IdentityError {
    /// Not a canonical, non-nil, lowercase Scaleway UUID.
    InvalidId,
    /// Invalid or ambiguous path component.
    InvalidName,
    /// Not an admitted bucket name.
    InvalidBucket,
    /// No such region in the reviewed inventory.
    UnknownRegion,
    /// No such zone in the reviewed inventory.
    UnknownZone,
    /// No such API version in the reviewed inventory.
    UnknownVersion,
    /// The resource name has invalid syntax, locality or partition.
    InvalidSrn,
    /// Invalid Scaleway messaging ARN or unsupported partition.
    InvalidMessagingArn,
    /// A valid resource name does not identify the expected resource scope.
    SrnMismatch,
}

impl fmt::Display for IdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidId => "invalid Scaleway UUID",
            Self::InvalidName => "invalid Scaleway resource name",
            Self::InvalidBucket => "invalid Scaleway bucket name",
            Self::UnknownRegion => "unknown Scaleway region",
            Self::UnknownZone => "unknown Scaleway zone",
            Self::UnknownVersion => "unknown Scaleway API version",
            Self::InvalidSrn => "invalid Scaleway resource URI",
            Self::InvalidMessagingArn => "invalid Scaleway messaging ARN",
            Self::SrnMismatch => "Scaleway resource scope mismatch",
        })
    }
}

impl core::error::Error for IdentityError {}

#[cfg(test)]
mod tests;
