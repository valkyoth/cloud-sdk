use super::{
    Data, Error, Labels, Prepared, Request, Text, Value, Vec, count, map, metrics::labels, text,
};
use crate::{
    cockpit::{Direction, Logs},
    wire::scalar::parse_u64,
};

/// One Loki stream in server order.
#[derive(Debug)]
pub struct Stream {
    /// Stream identity.
    pub labels: Labels,
    /// Ordered lines.
    pub lines: Vec<Line>,
}

/// One log entry; its text is never interpreted as JSON or a command.
#[derive(Debug)]
pub struct Line {
    /// Exact Unix nanosecond timestamp, parsed without floating point.
    pub nanos: u64,
    /// Untruncated line.
    pub message: Text,
    /// Optional per-entry structured metadata.
    pub metadata: Labels,
}

pub(super) fn streams(p: &Prepared<'_>, result: &Value) -> Result<Data, Error> {
    let Request::Logs(
        _,
        Logs::Range {
            span,
            limit,
            direction,
            ..
        },
    ) = p.request
    else {
        return Err(Error::Response);
    };
    let start = span.start.checked_mul(1_000_000_000).ok_or(Error::Limit)?;
    let end = span.end.checked_mul(1_000_000_000).ok_or(Error::Limit)?;
    let mut total = 0;
    let streams = map(result, p.bounds.items, |v| {
        let values = v.required("values")?;
        count(&mut total, values.array()?.len(), usize::from(limit))?;
        let mut previous = None;
        let lines = map(values, p.bounds.points, |item| {
            let (time, line, metadata) = match item.array()? {
                [time, line] => (time, line, Vec::new()),
                [time, line, metadata] => (time, line, labels(metadata, 65)?),
                _ => return Err(Error::Response),
            };
            let nanos = time.with_text(parse_u64)??;
            if !(start..end).contains(&nanos)
                || previous.is_some_and(|last| match direction {
                    Direction::Forward => nanos < last,
                    Direction::Backward => nanos > last,
                })
            {
                return Err(Error::Response);
            }
            previous = Some(nanos);
            Ok(Line {
                nanos,
                message: text(line, 262_144)?,
                metadata,
            })
        })?;
        Ok(Stream {
            labels: labels(v.required("stream")?, 15)?,
            lines,
        })
    })?;
    Ok(Data::Streams(streams))
}
