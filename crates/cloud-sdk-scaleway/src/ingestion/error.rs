use crate::credentials::CredentialError;
use cloud_sdk::{rate_limit::RetryAfter, transport::TransportFailure};
use core::fmt;

/// Includes the furthest observed delivery phase and final status, if known.
/// Anything after NotSent may have ingested data. No automatic replay.
pub type Failure = TransportFailure<Error>;

/// Outcome of an HTTP rejection, independent of any untrusted error text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Rejection {
    /// Invalid batch; a backend may already have accepted some records.
    Invalid,
    /// Token not accepted. The captured credential generation is retired.
    Unauthenticated,
    /// No permission. The captured generation is retired.
    Forbidden,
    /// Missing data source or endpoint.
    NotFound,
    /// Server, proxy or backend request-size ceiling.
    TooLarge,
    /// Selected representation was rejected.
    Unsupported,
    /// Throttled; an optional Retry-After observation is not replay permission.
    Quota,
    /// Loki reports ingestion blocked, including nonstandard HTTP 260.
    Blocked,
    /// Timeout or server/gateway failure with uncertain acceptance.
    Unavailable,
    /// Redirect refused. No returned location is used.
    Redirect,
    /// Non-success response without a product-specific mapping.
    Other,
}

/// Payload-free validation, codec, preparation or execution failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Error {
    /// Wrong project, signal, data source, region or transport.
    Binding,
    /// Product token is invalid, stale, busy or out of scope.
    Credential(CredentialError),
    /// A hard bound, caller limit, arithmetic or allocation check failed.
    Limit,
    /// Empty batch, group or stream.
    Empty,
    /// Malformed labels, dimensions, line metadata or name.
    Label,
    /// Invalid timestamp, duration or sample ordering.
    Time,
    /// Invalid telemetry shape, identifier or required value.
    Schema,
    /// Malformed, duplicate, truncated or over-nested JSON.
    Json,
    /// Invalid protobuf length, wire type or field.
    Protobuf,
    /// Invalid Jaeger binary Batch or collection length.
    Thrift,
    /// Compression refused the bounded input or output buffer.
    Compression,
    /// The request, policy or credential header could not be prepared.
    Policy,
    /// The one-attempt cost review did not authorize dispatch.
    Cost(cloud_sdk::operation::ExecutionPermitError),
    /// Trusted executor failed. Check delivery phase before reconciliation.
    Transport,
    /// Incomplete upload or invalid acknowledgment. Do not infer success.
    Acknowledgment,
    /// Server rejection, possibly after partial ingestion.
    Rejected {
        /// Status classification; no response body or text is retained.
        reason: Rejection,
        /// Validated Retry-After, if supplied and parseable.
        retry_after: Option<RetryAfter>,
    },
}

impl From<CredentialError> for Error {
    fn from(value: CredentialError) -> Self {
        Self::Credential(value)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Binding => "Cockpit data source binding rejected",
            Self::Credential(_) => "Cockpit token rejected",
            Self::Limit => "Cockpit ingestion limit exceeded",
            Self::Empty => "empty telemetry batch or group",
            Self::Label => "invalid telemetry label",
            Self::Time => "invalid telemetry time",
            Self::Schema => "invalid telemetry shape",
            Self::Json => "invalid telemetry JSON",
            Self::Protobuf => "invalid telemetry protobuf",
            Self::Thrift => "invalid Jaeger batch",
            Self::Compression => "telemetry compression failed",
            Self::Policy => "Cockpit request policy rejected",
            Self::Cost(_) => "Cockpit ingestion cost approval rejected",
            Self::Transport => "Cockpit transfer failed",
            Self::Acknowledgment => "invalid Cockpit acknowledgment",
            Self::Rejected { .. } => "Cockpit ingestion rejected",
        })
    }
}

impl core::error::Error for Error {}
