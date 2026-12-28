//! Source-bound Prometheus Remote Read, single-block `SAMPLES` profile.
//!
//! Build one or more exact-metric selectors and submit the sealed request
//! through a [Session]. Query values, labels and samples are sensitive.
//!
//! ```
//! use cloud_sdk_scaleway::{
//!     cockpit::{Bounds, Source, remote_read::{Matcher, Prepared, Query}},
//!     endpoint::CockpitKind,
//!     identity::{ProjectId, Region, ResourceId},
//! };
//! # fn main() -> Result<(), Box<dyn core::error::Error>> {
//! let project = ProjectId::new("11111111-2222-4333-8444-555555555555")?;
//! let id = ResourceId::new("22222222-2222-4333-8444-555555555555")?;
//! let source = Source::new(project, Region::FrPar, CockpitKind::Metrics, id)?;
//! let selectors = [Matcher::equal("__name__", "up"), Matcher::equal("job", "edge")];
//! let queries = [Query { start_ms: 1000, end_ms: 2000, matchers: &selectors }];
//! let mut storage = [0; 512];
//! let request = Prepared::new(source, &queries, Bounds::default(), &mut storage)?;
//! assert_eq!(request.query_count(), 1);
//! # Ok(())
//! # }
//! ```
mod decode;
mod error;
mod execution;
#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
mod native;
mod policy;
mod request;
mod response;
mod session;

use super::{Bounds, Completion, Grant, Observation, Scratch, Source, Text};
pub use error::Error;
#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
pub use native::Native;
pub use request::{Matcher, Prepared, Query};
pub use response::{Label, QueryResult, Response, Sample, Series};
pub use session::{Budget, Session, Submission};

const TARGET: &str = "/prometheus/api/v1/read";
const MEDIA: &str = "application/x-protobuf";
const MAX_LABELS: usize = 64;
const METRIC: &str = "__name__";

fn label(name: &str, value: &str) -> Result<(), Error> {
    if name.len() > 128 || value.len() > 1024 {
        return Err(Error::Limit);
    }
    super::types::label(name).map_err(|_| Error::Label)?;
    if value.chars().any(char::is_control) {
        return Err(Error::Label);
    }
    if name == METRIC
        && (!value.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '_' | ':'))
            || !value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b':')))
    {
        return Err(Error::Label);
    }
    Ok(())
}
