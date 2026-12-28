//! Source-locked serverless Generative API operations.
//!
//! Prepare against an explicit project and project-path mode. Use only a
//! trusted raw HTTPS executor. Remote references, schemas and tool calls
//! are data; the SDK never follows them or runs model-supplied code.
//! Each priced request requires an independently confirmed C13 permit.
//! Neither rate-limit evidence nor a transport failure authorizes a retry.

use crate::{credentials::CredentialError, progress::ProgressError, workflow::WorkflowError};
use cloud_sdk::operation::ExecutionPermitError;
use core::fmt;

mod dispatch;
mod encode;
mod input;
#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
mod native;
mod prepare;
mod reply;
#[cfg(test)]
mod tests;

pub use dispatch::{Buffers, Clock, Events, Failure, StreamBuffers};
pub use input::*;
#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
pub use native::*;
pub use prepare::{Call, Operation, Permit, Plan, Prepared, Request, Workspace, rate_scope};
pub use reply::*;

/// Local, payload-free rejection. No user text or nested transport payloads.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Error {
    /// Invalid or conflicting input parameters.
    Input,
    /// The selected model or feature is outside the reviewed profile.
    Unsupported,
    /// Invalid document, incompatible result or inconsistent response identity.
    Schema,
    /// Local allocation, byte, count, numeric or token ceiling.
    Limit,
    /// The endpoint, project, operation or authentication policy did not match.
    Binding,
    /// The supplied credential generation was not usable.
    Credential(CredentialError),
    /// Rejected confirmation or review context.
    Workflow(WorkflowError),
    /// Invalid, expired or already used authority.
    Permit(ExecutionPermitError),
    /// Canonical fingerprint could not be admitted.
    Fingerprint,
    /// The scope, retained quota headers or schedule were rejected.
    Progress(ProgressError),
    /// A cooldown is active. Only the caller may schedule future work.
    CoolingDown,
    /// The executor failed; see the failure's phase and observed status.
    Transport,
    /// A response was rejected before typed decoding.
    Response,
    /// A remote in-band error, even after HTTP success.
    StreamError,
    /// EOF or a terminal marker arrived before required completion evidence.
    Incomplete,
    /// This stream was already interrupted, cancelled or rejected.
    Closed,
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "Generative API: {self:?}")
    }
}
impl core::error::Error for Error {}

impl From<crate::wire::CodecError> for Error {
    fn from(error: crate::wire::CodecError) -> Self {
        use crate::wire::CodecError::*;
        match error {
            Limit | Allocation | BufferTooSmall => Self::Limit,
            _ => Self::Schema,
        }
    }
}

/// Caller-selected ceilings. A generation budget counts all choices; it
/// does not estimate tokenizer-specific prompt size or remote billing.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Encoded request bytes, not including HTTP headers.
    pub request: usize,
    /// Maximum buffered response or aggregate stream size.
    pub response: usize,
    /// Maximum sum of reviewed generated tokens across choices.
    pub output_tokens: u32,
}

impl Limits {
    fn check(self) -> Result<(), Error> {
        if self.request == 0 || !(1..=8_388_608).contains(&self.response) || self.output_tokens == 0
        {
            return Err(Error::Limit);
        }
        Ok(())
    }
}
