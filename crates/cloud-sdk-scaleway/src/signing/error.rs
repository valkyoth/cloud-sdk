use core::fmt;

/// Payload-free Signature Version 4 failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum SigningError {
    /// Origin, service, region or credential scope does not match.
    Scope,
    /// Missing operation identity or unsupported method, target or body.
    Operation,
    /// Invalid access or secret key material.
    Credential,
    /// Timestamp is outside the four-digit UTC year range.
    Timestamp,
    /// Lifetime is zero, too long, or exceeds the credential deadline.
    Expiry,
    /// The caller clock precedes issuance or reached the exclusive deadline.
    Stale,
    /// Invalid, ambiguous, or pre-authenticated headers.
    Header,
    /// Noncanonical query dialect or conflicting authentication fields.
    Query,
    /// No such signing mode for this service or request.
    Unsupported,
    /// Wire data exceeds an admitted length or count.
    Limit,
    /// A bounded allocation failed.
    Allocation,
    /// A fixed-size codec or crypto operation failed.
    Encoding,
    /// The streaming body was already taken or cannot continue after a failed read.
    Aborted,
}

impl fmt::Display for SigningError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Scope => "signing scope mismatch",
            Self::Operation => "invalid prepared signing operation",
            Self::Credential => "invalid signing credentials",
            Self::Timestamp => "invalid signing timestamp",
            Self::Expiry => "invalid signing lifetime",
            Self::Stale => "signing time window is not active",
            Self::Header => "invalid signed request header",
            Self::Query => "invalid signed request query",
            Self::Unsupported => "unsupported signing mode",
            Self::Limit => "signing size limit exceeded",
            Self::Allocation => "signing allocation failed",
            Self::Encoding => "signing encoding failed",
            Self::Aborted => "signed stream aborted or already consumed",
        })
    }
}

impl core::error::Error for SigningError {}

impl From<fmt::Error> for SigningError {
    fn from(_: fmt::Error) -> Self {
        Self::Limit
    }
}
