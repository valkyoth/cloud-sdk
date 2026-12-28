//! One-shot, billable, authenticated Cockpit HTTP ingestion.
//!
//! Create a [`Source`] from trusted custom-source settings, then a [`Batch`]
//! from typed samples or **uncompressed** telemetry. [`Client::prepare`]
//! checks signal and framing. Inspect the proposal and confirm each attempt
//! separately. No auto-retries, redirects, token lookup or remote reads.
//!
//! ```
//! use cloud_sdk_scaleway::ingestion::{Batch, Series, Sample, Format};
//! # fn main() -> Result<(), Box<dyn core::error::Error>> {
//! let batch = Batch::remote_write(&[Series {
//!     labels: &[("__name__", "queue_depth"), ("queue", "inbox")],
//!     samples: &[Sample { timestamp_ms: 1700000000000, value: 4.0 }],
//! }])?;
//! assert_eq!(batch.format(), Format::RemoteWrite);
//! assert_eq!(batch.items(), 1);
//! # Ok(())
//! # }
//! ```
//!
//! gRPC TraceService/Export, UDP, OTLP profiles and query endpoints are
//! intentionally absent. See `docs/SCALEWAY_INGESTION.md` for the pinned
//! send profiles, limits and ambiguous delivery rules.

mod batch;
mod client;
mod dispatch;
mod error;
mod format;
mod jaeger;
mod json;
#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
mod native;
mod proto;
mod push;
mod request;
mod response;

pub use batch::{Batch, MAX_BATCH_BYTES, MAX_ITEMS, MAX_LINE_BYTES};
pub use client::{Client, Proposal, Source, Submission};
pub use error::{Error, Failure, Rejection};
pub use format::{Compression, Encoding, Format, Operation, Signal};
#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
pub use native::RequestTimeouts;
pub use push::{Entry, LogStream, Sample, Series};
pub use response::{Acceptance, Receipt};

#[cfg(test)]
mod tests;
