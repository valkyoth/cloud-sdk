//! Bounded Loki log tail over a single trusted WSS connection.
//!
//! Prepare a [Query] for a [LogSource], then [authorize](Session::authorize)
//! that exact selection. A [Permit] is consumed even if the future is dropped.
//! No HTTP executor handles this protocol. Implementing [Origin] and the
//! connector/socket traits is a trust boundary, not a way to accept arbitrary URLs.
//! Inspect both [Event::dropped_entries] and [Session::last_submission].
//! Neither a clean close nor the absence of reported drops proves completeness.

mod connector;
mod decode;
mod error;
mod execute;
mod opening;
mod request;
mod session;
mod window;

pub use connector::*;
pub use decode::{DroppedEntry, Event};
pub use error::Error;
pub use request::{Endpoint, Limits, LogSource, Prepared, Query};
pub use session::{Budget, Flow, Permit, Progress, Report, Session, Stop};
pub use window::Deadline;

use super::{Grant, Observation, Source};
use cloud_sdk::operation::OperationId;
use cloud_sdk_sanitization::SecretBuffer;

/// Dedicated operation identifier. Not a finite HTTP action or an ingestion grant.
pub const OPERATION: OperationId = cloud_sdk::operation_id!("cockpit_log_tail");

/// The only supported upgrade path. The query is always generated.
pub const PATH: &str = "/loki/api/v1/tail";

#[cfg(test)]
mod tests;
