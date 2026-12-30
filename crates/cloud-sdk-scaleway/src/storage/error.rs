use core::fmt;

/// Checked result; diagnostics never carry caller data or wire bodies.
pub type Result<T> = core::result::Result<T, Error>;

/// Recognized provider failures. Unknown codes never change dispatch behavior.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Code {
    /// Access denied, including invalid credentials.
    Denied,
    /// Absent bucket, object, version or upload.
    Missing,
    /// Bucket ownership or state conflict.
    Conflict,
    /// Failed request precondition.
    Precondition,
    /// Wrong region or redirect. Never automatically followed.
    Region,
    /// Payload integrity failure.
    Digest,
    /// Request throttled. No automatic replay.
    Throttled,
    /// Other well-formed error or status-only failure.
    Other,
}

/// Failures before, during or after a single exchange.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Error {
    /// Unsupported action, address style or combination of fields.
    Unsupported,
    /// Invalid input, identifier, encoding or cardinality.
    Input,
    /// Endpoint, project, bucket, region or object binding mismatch.
    Scope,
    /// Explicit approval does not match this operation or effect.
    Consent,
    /// Size, count, framing or scratch budget exceeded.
    Limit,
    /// Fallible storage reservation failed.
    Allocation,
    /// Signing or independent credential verification failed before dispatch.
    Signing,
    /// The transport confirmed that it did not send the request. No automatic retry.
    NotSent,
    /// A transport failed after handoff. Delivery is uncertain.
    DeliveryUnknown,
    /// Missing, malformed, contradictory or unexpected response data.
    Response,
    /// Body length, validator or checksum mismatch.
    Integrity,
    /// The service rejected the operation, including an embedded S3 error.
    Service {
        /// HTTP status, possibly 200 for a failed copy or completion.
        status: u16,
        /// Redacted classification.
        code: Code,
    },
}

impl Error {
    pub(super) fn transport(
        phase: cloud_sdk::transport::DeliveryPhase,
        status: Option<cloud_sdk::transport::StatusCode>,
    ) -> Self {
        if phase == cloud_sdk::transport::DeliveryPhase::NotSent && status.is_none() {
            Self::NotSent
        } else {
            Self::DeliveryUnknown
        }
    }
}

impl From<crate::wire::CodecError> for Error {
    fn from(error: crate::wire::CodecError) -> Self {
        match error {
            crate::wire::CodecError::BufferTooSmall | crate::wire::CodecError::Limit => Self::Limit,
            _ => Self::Response,
        }
    }
}

impl From<alloc::collections::TryReserveError> for Error {
    fn from(_: alloc::collections::TryReserveError) -> Self {
        Self::Allocation
    }
}

impl From<core::fmt::Error> for Error {
    fn from(_: core::fmt::Error) -> Self {
        Self::Limit
    }
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "S3: {self:?}")
    }
}

impl core::error::Error for Error {}
