use super::Text;
use alloc::vec::Vec;
use cloud_sdk_sanitization::sanitize_value;
use core::{cmp::Ordering, fmt};

/// Fully validated batch. No partial result is exposed during decoding.
pub struct Response(pub(super) Vec<QueryResult>);

impl Response {
    /// Exactly one result per query, in submitted order.
    #[must_use]
    pub fn results(&self) -> &[QueryResult] {
        &self.0
    }
}

impl fmt::Debug for Response {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("RemoteReadResponse([redacted])")
    }
}

/// All series for one query; an empty result is a successful miss.
pub struct QueryResult(pub(super) Vec<Series>);

impl QueryResult {
    /// Unique series, normalized into full label-set order.
    #[must_use]
    pub fn series(&self) -> &[Series] {
        &self.0
    }
}

/// One matched metric with a nonempty sequence of scalar samples.
pub struct Series {
    pub(super) labels: Vec<Label>,
    pub(super) samples: Vec<Sample>,
}

impl Series {
    /// Strictly ordered by label name; includes `__name__`.
    #[must_use]
    pub fn labels(&self) -> &[Label] {
        &self.labels
    }

    /// Strictly increasing millisecond timestamps.
    #[must_use]
    pub fn samples(&self) -> &[Sample] {
        &self.samples
    }

    pub(super) fn compare(&self, other: &Self) -> Ordering {
        for (lhs, rhs) in self.labels.iter().zip(&other.labels) {
            let order = lhs.with_pair(|a, b| rhs.with_pair(|x, y| (a, b).cmp(&(x, y))));
            if order != Ordering::Equal {
                return order;
            }
        }
        self.labels.len().cmp(&other.labels.len())
    }
}

/// Sensitive name and value. Both text allocations are cleared on drop.
pub struct Label(pub(super) Text, pub(super) Text);

impl Label {
    /// Inspect a name and value together. The caller owns cleanup of copies.
    pub fn with_pair<T>(&self, inspect: impl FnOnce(&str, &str) -> T) -> T {
        self.0
            .with_text(|name| self.1.with_text(|value| inspect(name, value)))
    }
}

/// One raw Prometheus scalar. Values preserve IEEE-754 bit patterns,
/// including signed zero, infinities and the Prometheus stale marker.
pub struct Sample {
    pub(super) time: i64,
    pub(super) bits: u64,
}

impl Sample {
    /// Unix milliseconds, inclusive of the selected endpoints.
    #[must_use]
    pub const fn timestamp_ms(&self) -> i64 {
        self.time
    }

    /// Original value. Callers must account for non-finite samples.
    #[must_use]
    pub const fn value(&self) -> f64 {
        f64::from_bits(self.bits)
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        sanitize_value(&mut self.time);
        sanitize_value(&mut self.bits);
    }
}
