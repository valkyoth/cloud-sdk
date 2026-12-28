//! Single-use execution for source-compiled Scaleway control operations.
//!
//! A generated binding supplies a final, typed request. Ordinary reads and
//! confirmed operations share response handling, but only confirmed operations
//! mint permits. No retries, redirects, clock source or background execution.

mod dispatch;
mod error;
mod fingerprint;
mod plan;
mod policy;
mod provider;
mod response;

pub use crate::workflow::{Approval, Delivery, RemoteState, Resolution, Risk};
pub use cloud_sdk::operation::{
    PermitClock, PermitContext, PermitTimestamp, PermitValidity, PlanCost,
};
pub use cloud_sdk::rate_limit::WallClockTimestamp;
pub use dispatch::Dispatch;
pub use error::{ExecuteError, PlanError};
pub use plan::{Decision, Plan, PlanStorage};
pub use provider::{
    ErrorBodyError, ErrorDetail, ErrorDocument, ErrorField, ErrorKind, ProviderError,
};
pub use response::{Metadata, Response};

use crate::endpoint::Destination;
use cloud_sdk::Method;
use cloud_sdk::operation::OperationId;
use cloud_sdk::transport::RequestTarget;

/// Complete final request from a source-owned operation descriptor.
/// This type is deliberately not a public arbitrary-HTTP escape hatch.
pub(super) struct Call<'a> {
    pub(super) destination: Destination<'a>,
    pub(super) target: RequestTarget<'a>,
    pub(super) method: Method,
    pub(super) operation: OperationId,
    pub(super) risk: Risk,
    pub(super) precondition: bool,
    pub(super) body: Option<&'a [u8]>,
    pub(super) binary: bool,
    pub(super) success: Success,
}

/// Source-selected success contract. A schema-family wildcard is deliberately
/// narrowed, not permission to accept every status in 200..=299.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "Wildcard success codes are staged for the SDK compatibility bindings"
    )
)]
pub(super) enum Success {
    Json200,
    Json201,
    Empty204,
    Json2xx,
    Empty2xx,
    Binary200,
}

// Preserve the two authority paths across preparation, issuance and reservation.
// Both variants stay inline; acquiring authority must not depend on Box::new.
enum Authority<R, C> {
    Read(R),
    Confirmed(C),
}

/// Maximum request or successful representation size. An operation's model
/// and the caller's response storage can impose tighter bounds.
pub const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;
/// Independent error envelope bound, including on bodyless success operations.
pub const MAX_ERROR_BYTES: usize = 65_536;

#[cfg(test)]
mod tests;
