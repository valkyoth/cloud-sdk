use super::{
    Data, Error, Prepared, Request, Text, Value, Vec, count, map, optional, push, required, text,
};
use crate::{cockpit::Traces, wire::scalar::parse_u64};

/// Tempo search projection. Partial traces may have no root metadata.
#[derive(Debug)]
pub struct TraceHit {
    /// Hexadecimal trace ID.
    pub id: Text,
    /// Root service, when available.
    pub service: Option<Text>,
    /// Root operation, when available.
    pub name: Option<Text>,
    /// First observed Unix nanosecond.
    pub start: u64,
    /// Trace duration in milliseconds.
    pub duration_ms: u32,
}

/// A trace span. Parent absence denotes a possible root.
#[derive(Debug)]
pub struct TraceSpan {
    /// Span ID in the source spelling.
    pub id: Text,
    /// Optional parent ID.
    pub parent: Option<Text>,
    /// Operation name.
    pub name: Text,
    /// Start in Unix nanoseconds.
    pub start: u64,
    /// End in Unix nanoseconds.
    pub end: u64,
}

/// Tag names grouped by Tempo scope.
#[derive(Debug)]
pub struct ScopeTags {
    /// Resource, span, intrinsic or another server-observed scope.
    pub name: Text,
    /// Unique tag names in this scope.
    pub tags: Vec<Text>,
}

/// One v2 tag value.
#[derive(Debug)]
pub struct TagValue {
    /// Upstream type spelling.
    pub kind: Text,
    /// Exact wire text.
    pub value: Text,
}

fn nanos(v: &Value, key: &str) -> Result<u64, Error> {
    Ok(v.required(key)?.with_text(parse_u64)??)
}

fn hex(value: &str, bytes: usize) -> bool {
    value.len() == bytes.saturating_mul(2)
        && value.bytes().all(|b| b.is_ascii_hexdigit())
        && value.bytes().any(|b| b != b'0')
}

fn span_id(value: &str) -> bool {
    if hex(value, 8) {
        return true;
    }
    let mut bytes = [0; 8];
    value.len() == 12
        && matches!(
            base64_ng::STRICT_STANDARD_PADDED.decode_into(value.as_bytes(), &mut bytes),
            Ok(8)
        )
        && bytes != [0; 8]
}

fn matches_id(actual: &str, id: &str) -> bool {
    if actual.eq_ignore_ascii_case(id) {
        return true;
    }
    // Tempo's protobuf JSON encodes byte IDs in standard Base64, while
    // OTLP JSON uses hex. Compare bytes to the separately selected ID.
    let mut bytes = [0; 16];
    if actual.len() != 24
        || !matches!(
            base64_ng::STRICT_STANDARD_PADDED.decode_into(actual.as_bytes(), &mut bytes),
            Ok(16)
        )
    {
        return false;
    }
    id.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .zip(bytes)
        .all(|(pair, byte)| {
            core::str::from_utf8(pair)
                .ok()
                .and_then(|s| u8::from_str_radix(s, 16).ok())
                == Some(byte)
        })
}

fn spans(p: &Prepared<'_>, root: &Value, id: &str) -> Result<Data, Error> {
    let mut result = Vec::new();
    let batches = either(root, "batches", "resourceSpans")?.array()?;
    if batches.len() > p.bounds.items {
        return Err(Error::Limit);
    }
    let mut scopes = 0;
    for batch in batches {
        let groups = either(batch, "scopeSpans", "instrumentationLibrarySpans")?.array()?;
        count(&mut scopes, groups.len(), p.bounds.items)?;
        for group in groups {
            for span in group.required("spans")?.array()? {
                if !span.required("traceId")?.with_text(|v| matches_id(v, id))? {
                    return Err(Error::Scope);
                }
                let span_id_text = required(span, "spanId", 16)?;
                let parent =
                    optional(span, "parentSpanId", 16)?.filter(|s| !s.with_text(str::is_empty));
                let start = nanos(span, "startTimeUnixNano")?;
                let end = nanos(span, "endTimeUnixNano")?;
                if !span_id_text.with_text(span_id)
                    || parent
                        .as_ref()
                        .is_some_and(|v| !v.with_text(span_id) || *v == span_id_text)
                    || end < start
                {
                    return Err(Error::Response);
                }
                push(
                    &mut result,
                    TraceSpan {
                        id: span_id_text,
                        parent,
                        start,
                        end,
                        name: required(span, "name", 4096)?,
                    },
                    p.bounds.points,
                )?;
            }
        }
    }
    if result.is_empty() {
        return Err(Error::Response);
    }
    Ok(Data::Spans(result))
}

fn either<'a>(v: &'a Value, a: &str, b: &str) -> Result<&'a Value, Error> {
    match (v.get(a)?, v.get(b)?) {
        (Some(child), None) | (None, Some(child)) => Ok(child),
        _ => Err(Error::Response),
    }
}

fn lookup<T>(
    root: &Value,
    key: &str,
    limit: u16,
    f: impl FnMut(&Value) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
    match root.get(key)? {
        Some(values) => map(values, usize::from(limit), f),
        // Tempo protobuf JSON can omit repeated fields with zero results.
        None if root
            .get("metrics")?
            .is_some_and(|m| m.kind() == super::Kind::Object) =>
        {
            Ok(Vec::new())
        }
        _ => Err(Error::Response),
    }
}

pub(super) fn decode(p: &Prepared<'_>, root: &Value) -> Result<Data, Error> {
    let Request::Traces(query) = p.request else {
        return Err(Error::Response);
    };
    if root.get("error")?.is_some() {
        return Err(Error::Query);
    }
    let mut total = 0;
    Ok(match query {
        Traces::Echo => return Err(Error::Response),
        Traces::ById { id, .. } => return spans(p, root, id),
        Traces::Search { limit, .. } => Data::Traces(lookup(root, "traces", limit, |v| {
            let id = required(v, "traceID", 32)?;
            if !id.with_text(|s| hex(s, 8) || hex(s, 16)) {
                return Err(Error::Response);
            }
            Ok(TraceHit {
                id,
                service: optional(v, "rootServiceName", 1024)?,
                name: optional(v, "rootTraceName", 4096)?,
                start: nanos(v, "startTimeUnixNano")?,
                duration_ms: u32::try_from(v.required("durationMs")?.unsigned()?)
                    .map_err(|_| Error::Response)?,
            })
        })?),
        Traces::Tags {
            limit, v2: false, ..
        } => Data::Names(lookup(root, "tagNames", limit, |v| text(v, 1024))?),
        Traces::Tags {
            limit, v2: true, ..
        } => Data::Scopes(lookup(root, "scopes", limit, |v| {
            let tags = v.required("tags")?;
            count(&mut total, tags.array()?.len(), usize::from(limit))?;
            Ok(ScopeTags {
                name: required(v, "name", 128)?,
                tags: map(tags, p.bounds.items, |v| text(v, 1024))?,
            })
        })?),
        Traces::Values {
            limit, v2: false, ..
        } => Data::Names(lookup(root, "tagValues", limit, |v| text(v, 2048))?),
        Traces::Values {
            limit, v2: true, ..
        } => Data::Tags(lookup(root, "tagValues", limit, |v| {
            Ok(TagValue {
                kind: required(v, "type", 64)?,
                value: text(v.required("value")?, 2048)?,
            })
        })?),
    })
}
