use super::{Action, Error, Params, Span, Via, label};

/// Server-side log ordering.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Direction {
    /// Oldest first.
    Forward,
    /// Newest first.
    Backward,
}

/// Loki's finite HTTP queries. WebSocket tail is deliberately absent.
#[derive(Clone, Copy)]
pub enum Logs<'a> {
    /// Instant metric LogQL query. Time is in Unix seconds.
    Instant {
        /// Unencoded service query expression.
        query: &'a str,
        /// Unix time in seconds.
        time: u64,
    },
    /// Range LogQL query. Step in seconds; limit counts stream entries.
    Range {
        /// Unencoded service query expression.
        query: &'a str,
        /// Explicit start and end bounds.
        span: Span,
        /// Nonzero step in seconds.
        step: u32,
        /// Explicit result limit within Bounds.
        limit: u16,
        /// Requested stream order.
        direction: Direction,
    },
    /// Series matching the supplied stream selectors.
    Series {
        /// Distinct match[] selectors.
        selectors: &'a [&'a str],
        /// Explicit start and end bounds.
        span: Span,
    },
    /// List labels, optionally filtered by stream selector.
    Labels {
        /// Optional stream selector.
        selector: Option<&'a str>,
        /// Explicit start and end bounds.
        span: Span,
    },
    /// Same discovery semantics on the supported singular alias.
    Label {
        /// Optional stream selector.
        selector: Option<&'a str>,
        /// Explicit start and end bounds.
        span: Span,
    },
    /// Values of an explicitly named stream label.
    Values {
        /// Single label name, not a path.
        label: &'a str,
        /// Optional stream selector.
        selector: Option<&'a str>,
        /// Explicit start and end bounds.
        span: Span,
    },
}

impl Logs<'_> {
    pub(in crate::cockpit) fn action(self, via: Via) -> Result<Action, Error> {
        match self {
            Self::Instant { .. } => Action::LogInstant,
            Self::Range { .. } => Action::LogRange,
            Self::Series { .. } => Action::LogSeries,
            Self::Labels { .. } => Action::LogLabels,
            Self::Label { .. } => Action::LogLabel,
            Self::Values { .. } => Action::LogValues,
        }
        .via(via)
    }

    pub(in crate::cockpit) fn emit(self, p: &mut Params<'_, '_>) -> Result<(), Error> {
        match self {
            Self::Instant { query, time } => {
                p.pair("query", query)?;
                p.number("time", super::timestamp(time, true)?)
            }
            Self::Range {
                query,
                span,
                step,
                limit,
                direction,
            } => {
                if usize::from(limit) > p.bounds.points {
                    return Err(Error::Limit);
                }
                p.pair("query", query)?;
                span.range(p, step, true)?;
                p.limit(limit)?;
                p.pair(
                    "direction",
                    match direction {
                        Direction::Forward => "forward",
                        Direction::Backward => "backward",
                    },
                )
            }
            Self::Series { selectors, span } => {
                p.selectors(selectors, true)?;
                span.emit(p, true)
            }
            Self::Values { selector, span, .. }
            | Self::Labels { selector, span }
            | Self::Label { selector, span } => {
                if let Self::Values { label: name, .. } = self {
                    label(name)?;
                }
                if let Some(value) = selector {
                    p.pair("query", value)?;
                }
                span.emit(p, true)
            }
        }
    }
}
