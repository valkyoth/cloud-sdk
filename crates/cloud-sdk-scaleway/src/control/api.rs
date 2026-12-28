//! Schema-locked operation markers, borrowed fields and checked response views.

use crate::endpoint::{ControlPlane, Destination};
use crate::identity::{ApiVersion, Locality};
use crate::wire::json::Value;
use crate::workflow::Risk;
use cloud_sdk::{Method, ServiceId, operation::OperationId};
use core::fmt;

pub mod archives;
mod catalogue;
mod define;
mod dispatch;
mod fields;
mod input;
mod intent;
mod output;
mod pager;
mod response;
mod schema;
mod special;
mod validation;
mod watcher;
mod wire;

#[cfg(test)]
mod tests;

#[rustfmt::skip]
mod generated;
pub use catalogue::{OperationInfo, Pagination, find_operation, operations};
pub use dispatch::{Authorized, CallError, Prepared, Reviewed};
pub use fields::{
    Array, Bytes, DataType, Decimal, Dictionary, Field, Item, Object, Point, Structured, Text,
};
pub use generated::*;
pub use input::Record;
pub use intent::*;
pub use output::{Entries, List, Observed, Presence, View};
pub use pager::{PageError, PageStorage, ReadPager};
pub use response::{ControlResponse, Page};
pub use special::Measurement;
pub use watcher::{JobObservation, JobPolling, JobWatch, JobWatchError};

use input::{Assigned, Part};
use schema::{Definition, Member, Rule};

/// Invalid local intent or response. No field values or provider payloads are formatted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum ContractError {
    /// A required property or non-empty body is absent.
    Missing,
    /// Repeated assignments and duplicate keys are never merged.
    Duplicate,
    /// Wrong shape, type, enum, pattern, syntax, or range.
    Value,
    /// Mutually exclusive fields or missing dependent fields.
    Combination,
    /// A request, response or destination disagrees with trusted scope.
    Scope,
    /// An API version, service, authority or locality was not admitted.
    Route,
    /// An explicit decision or operation-specific condition is missing.
    Intent,
    /// Traversal, field, array, length or capacity limit.
    Limit,
    /// Unable to reserve bounded storage.
    Allocation,
}

impl fmt::Display for ContractError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Missing => "required Scaleway field missing",
            Self::Duplicate => "duplicate Scaleway field",
            Self::Value => "invalid Scaleway value",
            Self::Combination => "invalid Scaleway field combination",
            Self::Scope => "Scaleway identity or scope mismatch",
            Self::Route => "Scaleway service route mismatch",
            Self::Intent => "explicit Scaleway intent required",
            Self::Limit => "Scaleway contract limit exceeded",
            Self::Allocation => "Scaleway allocation failed",
        })
    }
}
impl core::error::Error for ContractError {}

impl From<crate::wire::CodecError> for ContractError {
    fn from(error: crate::wire::CodecError) -> Self {
        match error {
            crate::wire::CodecError::Allocation => Self::Allocation,
            crate::wire::CodecError::Limit => Self::Limit,
            crate::wire::CodecError::Duplicate => Self::Duplicate,
            _ => Self::Value,
        }
    }
}

type Result<T> = core::result::Result<T, ContractError>;

/// A record declared by the source generator. Cannot be implemented downstream.
pub trait Model: schema::Sealed + Send + Sync + 'static {}

/// A control operation and its exact response type, including empty responses.
pub trait Operation: Model + schema::Source {
    /// The success object, not shared with a different wire schema.
    type Output: Model;
    /// The exact upstream contract identity, not a URL.
    const ID: &'static str;
    /// Reviewed risk classification. Confirmation remains the caller's decision.
    const RISK: Risk;
    /// True for customer SDK contracts without a listed public HTTP schema.
    const EXPERIMENTAL: bool;
    /// True if the source marks this individual operation deprecated.
    /// The SDK does not switch wire versions automatically.
    const DEPRECATED: bool;

    /// Admit only a location in this operation's source contract.
    fn route(locality: Locality) -> Result<ControlPlane> {
        Self::SPEC.route(locality)
    }
}
