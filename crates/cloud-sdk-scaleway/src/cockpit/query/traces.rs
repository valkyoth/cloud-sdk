use super::{Action, Error, Params, Span, atom};

/// Tempo search scope. A missing scope means all scopes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TagScope {
    /// Resource attributes.
    Resource,
    /// Span attributes.
    Span,
    /// Tempo intrinsic attributes.
    Intrinsic,
}

/// Tempo JSON requests. A bounded interval is mandatory, including trace
/// lookup. Partial traces may be returned when a span falls outside it.
#[derive(Clone, Copy)]
pub enum Traces<'a> {
    /// Check Tempo readiness.
    Echo,
    /// Look up a canonical, lowercase, nonzero 128-bit trace ID.
    ById {
        /// Lowercase hexadecimal trace identifier.
        id: &'a str,
        /// Explicit start and end bounds.
        span: Span,
    },
    /// TraceQL search, capped by both limit and the caller's item ceiling.
    Search {
        /// Unencoded service query expression.
        query: &'a str,
        /// Explicit start and end bounds.
        span: Span,
        /// Explicit result limit within Bounds.
        limit: u16,
    },
    /// Tag names, with optional scope and explicit result version.
    Tags {
        /// Optional tag scope.
        scope: Option<TagScope>,
        /// Explicit start and end bounds.
        span: Span,
        /// Explicit result limit within Bounds.
        limit: u16,
        /// Request the separate v2 response model.
        v2: bool,
    },
    /// Tag values, with v2 preserving each value's type.
    Values {
        /// One canonical attribute name.
        tag: &'a str,
        /// Explicit start and end bounds.
        span: Span,
        /// Explicit result limit within Bounds.
        limit: u16,
        /// Request the separate v2 response model.
        v2: bool,
    },
}

impl Traces<'_> {
    pub(in crate::cockpit) fn action(self) -> Action {
        match self {
            Self::Echo => Action::TraceEcho,
            Self::ById { .. } => Action::TraceById,
            Self::Search { .. } => Action::TraceSearch,
            Self::Tags { v2: false, .. } => Action::TraceTags,
            Self::Tags { v2: true, .. } => Action::TraceTagsV2,
            Self::Values { v2: false, .. } => Action::TraceValues,
            Self::Values { v2: true, .. } => Action::TraceValuesV2,
        }
    }

    pub(in crate::cockpit) fn emit(self, p: &mut Params<'_, '_>) -> Result<(), Error> {
        match self {
            Self::Echo => Ok(()),
            Self::ById { id, span } => {
                if id.len() != 32
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
                    || id.bytes().all(|b| b == b'0')
                {
                    return Err(Error::Invalid);
                }
                span.emit(p, false)
            }
            Self::Search { query, span, limit } => {
                p.pair("q", query)?;
                span.emit(p, false)?;
                p.limit(limit)
            }
            Self::Tags {
                scope, span, limit, ..
            } => {
                if let Some(s) = scope {
                    p.pair(
                        "scope",
                        match s {
                            TagScope::Resource => "resource",
                            TagScope::Span => "span",
                            TagScope::Intrinsic => "intrinsic",
                        },
                    )?;
                }
                span.emit(p, false)?;
                p.limit(limit)
            }
            Self::Values {
                tag, span, limit, ..
            } => {
                atom(tag)?;
                span.emit(p, false)?;
                p.limit(limit)
            }
        }
    }
}
