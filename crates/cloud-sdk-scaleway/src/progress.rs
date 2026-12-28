//! Caller-driven Scaleway pagination, response metadata and rate gates.
//!
//! Match the policy to the operation, issue at most one prepared request for
//! a page guard and supply the actual decoded count and response byte length.
//! No function reads a clock, follows a URL, sleeps, sends or retries a request.
//! The cursor path takes all traversal storage from the caller.

mod cursor;
mod gate;
mod metadata;
mod numbered;
mod page;
mod scope;

pub use cursor::{CursorKind, CursorPager, CursorRequest, NextCursor};
pub use gate::{GateDecision, RateGate, ScheduleLimits};
pub use metadata::{RateBucket, RateHeaders, RateMetadata, ResetDuration};
pub use numbered::{NumberedPager, NumberedRequest, SizeParameter};
pub use page::{PageLimits, PageObservation, PageProgress, PageSize, TotalSource};
pub use scope::{PageScope, RateScope};

use cloud_sdk::pagination::{PagerDriverError, PaginationError};
use cloud_sdk::rate_limit::{DelayDecisionError, QuotaError, RetryAfterError};
use core::fmt;

/// Payload-free progress, header or scheduling failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ProgressError {
    /// The neutral pagination strategy rejected an observation.
    Pagination(PaginationError),
    /// Page sequencing was violated.
    Driver(PagerDriverError),
    /// A page size or position exceeds the selected operation profile.
    PageRange,
    /// A required total is missing.
    MissingTotal,
    /// The response contains conflicting or forbidden totals.
    UnexpectedTotal,
    /// Response bytes exceeded or exhausted the traversal budget.
    ByteBudget,
    /// Provider URLs are not a continuation for this strategy.
    UnexpectedLink,
    /// An opaque continuation is malformed or contradicts the end marker.
    InvalidCursor,
    /// The supplied operation, endpoint, account or rate partition differs.
    ScopeMismatch,
    /// A response header is incomplete, malformed or out of range.
    InvalidHeader,
    /// Invalid provider bucket metadata.
    Quota(QuotaError),
    /// Invalid standard retry metadata.
    RetryAfter(RetryAfterError),
    /// The advertised delay is not admissible.
    Delay(DelayDecisionError),
    /// Monotonic time regressed or a deadline overflowed.
    InvalidClock,
    /// Caller limits on elapsed time, delay or decisions were exceeded.
    ScheduleBudget,
    /// The caller stopped this gate or traversal.
    Cancelled,
}

impl From<PaginationError> for ProgressError {
    fn from(error: PaginationError) -> Self {
        Self::Pagination(error)
    }
}

impl From<PagerDriverError> for ProgressError {
    fn from(error: PagerDriverError) -> Self {
        match error {
            PagerDriverError::Strategy(error) => Self::Pagination(error),
            // Successful completion is handled before requesting a driver step.
            PagerDriverError::Terminal => Self::Cancelled,
            other => Self::Driver(other),
        }
    }
}

impl From<QuotaError> for ProgressError {
    fn from(error: QuotaError) -> Self {
        Self::Quota(error)
    }
}

impl fmt::Display for ProgressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Pagination(error) => return error.fmt(f),
            Self::Driver(error) => return error.fmt(f),
            Self::PageRange => "Scaleway page is outside its permitted range",
            Self::MissingTotal => "Scaleway response omitted the required total",
            Self::UnexpectedTotal => "Scaleway response totals are inconsistent",
            Self::ByteBudget => "Scaleway traversal byte budget exceeded",
            Self::UnexpectedLink => "Scaleway pagination does not accept a continuation URL",
            Self::InvalidCursor => "invalid Scaleway cursor or continuation flag",
            Self::ScopeMismatch => "Scaleway progress scope does not match",
            Self::InvalidHeader => "invalid Scaleway response metadata",
            Self::Quota(error) => return error.fmt(f),
            Self::RetryAfter(error) => return error.fmt(f),
            Self::Delay(error) => return error.fmt(f),
            Self::InvalidClock => "invalid Scaleway scheduling clock",
            Self::ScheduleBudget => "Scaleway scheduling budget exhausted",
            Self::Cancelled => "Scaleway progress cancelled",
        })
    }
}

impl core::error::Error for ProgressError {}

#[cfg(test)]
mod tests;
