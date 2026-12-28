use core::fmt;

/// Bounded diagnostics. Neither untrusted messages nor selector data are retained.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Error {
    /// Invalid batch, range or matcher selection.
    Invalid,
    /// Byte, time span, storage or cardinality limit.
    Limit,
    /// Project, region, source, authority or token audience mismatch.
    Scope,
    /// Missing explicit metrics read grant or invalid grant set.
    Permission,
    /// Invalid nonce or unreviewed submission.
    Intent,
    /// C13 rejected the evidence.
    Workflow(crate::workflow::WorkflowError),
    /// Reconcile an earlier submission first.
    Pending,
    /// Expired, revoked, rejected or otherwise unusable credential.
    Credential(crate::credentials::CredentialError),
    /// Stale or regressed clock, excessive delay or exhausted budget.
    Deadline,
    /// Caller cancellation.
    Cancelled,
    /// Transport failed. Check the retained [super::Submission].
    Transport,
    /// Unexpected HTTP status; no error body is released.
    Status(u16),
    /// HTTP 429. Not an instruction to retry.
    Throttled,
    /// Missing, ambiguous, streamed or otherwise unsupported media.
    Media,
    /// Missing or unsupported content coding.
    Encoding,
    /// Invalid HTTP response body or metadata.
    Response,
    /// Invalid or non-minimal raw Snappy block length.
    BlockLength,
    /// Raw Snappy block failed structural validation or compression.
    Snappy(pacn::snappy::SnappyError),
    /// Invalid protobuf envelope, key, cardinality of singular fields or scalar.
    Protobuf,
    /// Unreviewed protobuf field (including histograms or exemplars).
    Unsupported,
    /// Invalid, unsorted or duplicate label, or missing metric.
    Label,
    /// Result count, series identity or selector mismatch.
    Correlation,
    /// Missing, out-of-range, duplicate or out-of-order sample.
    Sample,
    /// Fallible heap storage could not be reserved.
    Allocation,
}

impl From<super::super::Error> for Error {
    fn from(error: super::super::Error) -> Self {
        use super::super::Error as C;
        match error {
            C::Scope => Self::Scope,
            C::Credential(cause) => Self::Credential(cause),
            C::Permission => Self::Permission,
            C::Allocation => Self::Allocation,
            C::Limit => Self::Limit,
            _ => Self::Invalid,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "Cockpit Remote Read: {self:?}")
    }
}

impl core::error::Error for Error {}
