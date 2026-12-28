use crate::{credentials::CredentialError, wire::CodecError};
use core::fmt;

/// Bounded failure classification. Never includes a target, token, peer reason or log text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Error {
    /// Invalid LogQL input, timestamp or delay.
    Input,
    /// Wrong region, tenant, source, route or actual TLS peer.
    Scope,
    /// Missing explicit read-only logs permission.
    Permission,
    /// Wrong approval or already spent nonce.
    Intent,
    /// Prior uncertain submission requires independent reconciliation.
    Pending,
    /// Insufficient scratch, invalid configuration or exhausted bound.
    Limit,
    /// A bounded allocation failed.
    Allocation,
    /// Generation, audience, readiness or expiry failure.
    Credential(CredentialError),
    /// Regressing clock, excessive delay or expired budget.
    Deadline,
    /// Cancelled locally or dropped. Check the retained phase before proceeding.
    Cancelled,
    /// No checked opening response or interrupted connection.
    Transport,
    /// Non-switching HTTP response. Redirects are terminal.
    Status(u16),
    /// HTTP 429; no automatic reconnect or retry.
    Throttled,
    /// Unauthenticated or invalid protocol switch.
    Upgrade,
    /// Invalid WebSocket traffic or inconsistent adapter accounting.
    Protocol,
    /// The peer sent an unsupported binary message.
    Binary,
    /// The connector observed buffer overflow or a lost message.
    Loss,
    /// Invalid document, including duplicate decoded keys.
    Wire(CodecError),
    /// Unexpected event shape, labels, timestamp or status.
    Message,
    /// The visitor could not accept an entire checked event.
    Consumer,
}

impl From<CodecError> for Error {
    fn from(value: CodecError) -> Self {
        match value {
            CodecError::Allocation => Self::Allocation,
            CodecError::Limit => Self::Limit,
            other => Self::Wire(other),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "Cockpit log tail: {self:?}")
    }
}

impl core::error::Error for Error {}
