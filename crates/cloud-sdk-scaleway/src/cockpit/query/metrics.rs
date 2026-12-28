use super::{Action, Error, Params, Span, Via, input, label};

/// Mimir query and Prometheus discovery requests. Expressions are opaque
/// PromQL, never interpolated into a path, header or another expression.
#[derive(Clone, Copy)]
pub enum Metrics<'a> {
    /// Evaluate once at the given Unix second.
    Instant {
        /// Unencoded service query expression.
        query: &'a str,
        /// Unix time in seconds.
        time: u64,
    },
    /// Evaluate at each step of the explicit interval.
    Range {
        /// Unencoded service query expression.
        query: &'a str,
        /// Explicit start and end bounds.
        span: Span,
        /// Nonzero step in seconds.
        step: u32,
    },
    /// Exemplars for a PromQL selector or expression.
    Exemplars {
        /// Unencoded service query expression.
        query: &'a str,
        /// Explicit start and end bounds.
        span: Span,
    },
    /// Match one to sixteen distinct selectors.
    Series {
        /// Distinct match[] selectors.
        selectors: &'a [&'a str],
        /// Explicit start and end bounds.
        span: Span,
    },
    /// Discover label names within an interval.
    Labels {
        /// Distinct match[] selectors.
        selectors: &'a [&'a str],
        /// Explicit start and end bounds.
        span: Span,
    },
    /// Discover values of one named label. GET only.
    Values {
        /// Single label name, not a path.
        label: &'a str,
        /// Distinct match[] selectors.
        selectors: &'a [&'a str],
        /// Explicit start and end bounds.
        span: Span,
    },
    /// Discover metric metadata. GET only.
    Metadata {
        /// Restrict discovery to this metric.
        metric: Option<&'a str>,
        /// Explicit result limit within Bounds.
        limit: u16,
    },
    /// Fetch build information. GET only.
    Build,
    /// Text exposition for explicit selectors. Billable GET only.
    Federate(&'a [&'a str]),
}

impl Metrics<'_> {
    pub(in crate::cockpit) fn action(self, via: Via) -> Result<Action, Error> {
        match self {
            Self::Instant { .. } => Action::MetricInstant,
            Self::Range { .. } => Action::MetricRange,
            Self::Exemplars { .. } => Action::MetricExemplars,
            Self::Series { .. } => Action::MetricSeries,
            Self::Labels { .. } => Action::MetricLabels,
            Self::Values { .. } => Action::MetricValues,
            Self::Metadata { .. } => Action::MetricMetadata,
            Self::Build => Action::MetricBuild,
            Self::Federate(_) => Action::Federate,
        }
        .via(via)
    }

    pub(in crate::cockpit) fn emit(self, p: &mut Params<'_, '_>) -> Result<(), Error> {
        match self {
            Self::Instant { query, time } => {
                p.pair("query", query)?;
                p.number("time", super::timestamp(time, false)?)
            }
            Self::Range { query, span, step } => {
                p.pair("query", query)?;
                span.range(p, step, false)
            }
            Self::Exemplars { query, span } => {
                p.pair("query", query)?;
                span.emit(p, false)
            }
            Self::Series { selectors, span } => {
                p.selectors(selectors, true)?;
                span.emit(p, false)
            }
            Self::Values {
                selectors, span, ..
            }
            | Self::Labels { selectors, span } => {
                if let Self::Values { label: name, .. } = self {
                    label(name)?;
                }
                p.selectors(selectors, false)?;
                span.emit(p, false)
            }
            Self::Metadata { metric, limit } => {
                if let Some(name) = metric {
                    input(name, 1024)?;
                    p.pair("metric", name)?;
                }
                p.limit(limit)
            }
            Self::Build => Ok(()),
            Self::Federate(selectors) => p.selectors(selectors, true),
        }
    }
}
