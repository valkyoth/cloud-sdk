//! Source-locked, buffered Cockpit HTTP requests.
//!
//! Use a control-plane selection to construct a [Source]. [Request::prepare]
//! validates a closed operation and freezes the exact target and body in
//! caller storage. [Session] accepts only a matching Cockpit product token.
//! Query text is sensitive. No arbitrary routes, callback URLs, tenant
//! headers, implicit retries or raw configuration submission.
//!
//! ```
//! use cloud_sdk_scaleway::{
//!     cockpit::{Action, Bounds, Error, Metrics, Request, Source, Via},
//!     endpoint::CockpitKind,
//!     identity::{ProjectId, Region, ResourceId},
//! };
//! # fn main() -> Result<(), Box<dyn core::error::Error>> {
//! let project = ProjectId::new("11111111-2222-4333-8444-555555555555")?;
//! let id = ResourceId::new("22222222-2222-4333-8444-555555555555")?;
//! let source = Source::new(project, Region::FrPar, CockpitKind::Metrics, id)?;
//! let query = Metrics::Instant { query: "up", time: 1_700_000_000 };
//! let mut storage = [0; 512];
//! let request = Request::Metrics(Via::Form, query)
//!     .prepare(source, Bounds::default(), &mut storage)?;
//! assert_eq!(request.action(), Action::MetricInstantForm);
//! assert_eq!(request.target(), "/prometheus/api/v1/query");
//! # Ok(())
//! # }
//! ```
mod admin;
mod catalog;
mod error;
mod execution;
#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
mod native;
mod policy;
mod prepared;
mod query;
#[cfg(feature = "remote-read")]
pub mod remote_read;
mod response;
mod session;
pub mod tail;
mod types;

pub use admin::{
    Alert, AlertConfig, Class, Label, Manager, Matcher, Rule, RuleGroup, Ruler, Rules, Silence,
};
pub use catalog::{Action, Descriptor, Grant, Via};
pub use error::Error;
#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
pub use native::Native;
pub use prepared::{Prepared, Request};
pub use query::{Direction, Logs, Metrics, Span, TagScope, Traces};
pub use response::*;
pub use session::{Budget, Completion, Observation, Scratch, Session, Submission};
pub use types::{Bounds, Source, Text};

use cloud_sdk::buffer::SnapshotEncoder;
type Writer<'a> = SnapshotEncoder<'a, Error>;
