use core::fmt;

/// Bounded failures, never including query text, credentials, labels or server messages.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Error {
    /// Invalid identifier, time, parameter or conflicting options.
    Invalid,
    /// Provider or caller cardinality, time range, size or scratch cap exceeded.
    Limit,
    /// Operation or method outside the reviewed intersection.
    Unsupported,
    /// Project, region, audience, data source, authority or selection mismatch.
    Scope,
    /// Missing explicit Cockpit token permission.
    Permission,
    /// Invalid caller nonce or mismatched action approval.
    Intent,
    /// C13 review rejected before dispatch.
    Workflow(crate::workflow::WorkflowError),
    /// An unresolved possibly delivered or unclassified exchange remains.
    Pending,
    /// Credential expired, rotated, rejected or not in scope.
    Credential(crate::credentials::CredentialError),
    /// Stale observation, excessive delay or exhausted budget.
    Deadline,
    /// Cooperative cancellation.
    Cancelled,
    /// Executor failed. Inspect the retained delivery classification.
    Transport,
    /// Unexpected HTTP status. No untrusted error details are retained.
    Status(u16),
    /// Rate limit. Not authorization to retry.
    Throttled,
    /// Wrong or ambiguous media type.
    Media,
    /// Uncorrelated, malformed or partial result.
    Response,
    /// A query engine returned an explicit failure, even on HTTP 200.
    Query,
    /// Bounded wire grammar or validation error.
    Wire(crate::wire::CodecError),
    /// Fallible heap storage could not be reserved.
    Allocation,
}

impl From<crate::wire::CodecError> for Error {
    fn from(error: crate::wire::CodecError) -> Self {
        match error {
            crate::wire::CodecError::Allocation => Self::Allocation,
            crate::wire::CodecError::Limit => Self::Limit,
            other => Self::Wire(other),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "Cockpit: {self:?}")
    }
}

impl core::error::Error for Error {}
