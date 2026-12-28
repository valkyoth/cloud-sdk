use super::{Error, Prepared, Progress};
use crate::{
    cockpit::{Labels, Line, Stream, Text, types::label},
    wire::{
        CodecError,
        json::{Value, decode},
        scalar::parse_u64,
    },
};
use alloc::vec::Vec;

/// One dropped entry reported by Loki. This is not a log line or a resume cursor.
#[derive(Debug)]
pub struct DroppedEntry {
    /// Stream labels, protected like line contents.
    pub labels: Labels,
    /// Exact Unix nanoseconds.
    pub nanos: u64,
}

/// One completely checked message in wire order. Timestamps may repeat or
/// arrive out of order. Always inspect the drop records as well as the streams.
#[derive(Debug)]
pub struct Event {
    /// Exactly the received streams. No regrouping, sorting or deduplication.
    pub streams: Vec<Stream>,
    /// All explicitly reported drops, including repeats.
    pub dropped_entries: Vec<DroppedEntry>,
}

fn fields(value: &Value, allowed: &[&str]) -> Result<(), Error> {
    let mut unknown = false;
    value.visit_fields(|name, _| {
        unknown |= !allowed.contains(&name);
        Ok(())
    })?;
    if unknown {
        return Err(Error::Message);
    }
    Ok(())
}

fn text(value: &Value, max: usize) -> Result<Text, Error> {
    value.with_text(|v| {
        Text::new(v, max).map_err(|e| match e {
            crate::cockpit::Error::Limit => Error::Limit,
            _ => Error::Allocation,
        })
    })?
}

fn labels(data: &Value) -> Result<Labels, Error> {
    let mut labels = Vec::new();
    let mut error = None;
    data.visit_fields(|name, value| {
        let mut add = || {
            if labels.len() >= 15 {
                return Err(Error::Limit);
            }
            label(name).map_err(|_| Error::Message)?;
            let name = Text::new(name, 1024).map_err(|_| Error::Allocation)?;
            labels.try_reserve(1).map_err(|_| Error::Allocation)?;
            labels.push((name, text(value, 2048)?));
            Ok(())
        };
        add().map_err(|cause| {
            error = Some(cause);
            CodecError::InvalidJson
        })
    })
    .map_err(|cause| error.unwrap_or_else(|| cause.into()))?;
    Ok(labels)
}

fn timestamp(value: &Value, start: u64) -> Result<u64, Error> {
    value.with_text(|v| {
        if v.len() > 19 || !v.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Message);
        }
        let nanos = parse_u64(v)?;
        if nanos < start || i64::try_from(nanos).is_err() {
            return Err(Error::Message);
        }
        Ok(nanos)
    })?
}

fn allocate<T>(n: usize, limit: usize) -> Result<Vec<T>, Error> {
    if n > limit {
        return Err(Error::Limit);
    }
    let mut list = Vec::new();
    list.try_reserve_exact(n).map_err(|_| Error::Allocation)?;
    Ok(list)
}

impl Prepared<'_> {
    pub(super) fn decode(&self, bytes: &[u8], progress: Progress) -> Result<(Event, usize), Error> {
        let root = decode(bytes, self.limits.message_bytes)?;
        // Do not silently discard future loss, error or status fields.
        fields(&root, &["streams", "dropped_entries"])?;
        let remaining = self
            .limits
            .entries
            .checked_sub(progress.lines)
            .and_then(|n| n.checked_sub(progress.reported_drops))
            .ok_or(Error::Limit)?;
        let drops = root
            .get("dropped_entries")?
            .map(Value::array)
            .transpose()?
            .unwrap_or_default();
        let mut dropped_entries = allocate(drops.len(), remaining)?;
        for entry in drops {
            fields(entry, &["labels", "timestamp"])?;
            dropped_entries.push(DroppedEntry {
                labels: labels(entry.required("labels")?)?,
                nanos: timestamp(entry.required("timestamp")?, self.start)?,
            });
        }
        let max = remaining.checked_sub(drops.len()).ok_or(Error::Limit)?.min(
            usize::from(self.limit)
                .checked_sub(progress.lines)
                .ok_or(Error::Limit)?,
        );
        // Loki can omit either empty array. A drops-only event is still evidence.
        let rows = root
            .get("streams")?
            .map(Value::array)
            .transpose()?
            .unwrap_or_default();
        let mut streams = allocate(rows.len(), max)?;
        let mut count = 0usize;
        for row in rows {
            fields(row, &["stream", "values"])?;
            let values = row.required("values")?.array()?;
            if values.is_empty() {
                return Err(Error::Message);
            }
            let mut lines = allocate(values.len(), max.checked_sub(count).ok_or(Error::Limit)?)?;
            count = count.checked_add(values.len()).ok_or(Error::Limit)?;
            for entry in values {
                let [time, message] = entry.array()? else {
                    return Err(Error::Message);
                };
                lines.push(Line {
                    nanos: timestamp(time, self.start)?,
                    message: text(message, 262_144)?,
                    metadata: Vec::new(),
                });
            }
            streams.push(Stream {
                labels: labels(row.required("stream")?)?,
                lines,
            });
        }
        if count == 0 && dropped_entries.is_empty() {
            return Err(Error::Message);
        }
        Ok((
            Event {
                streams,
                dropped_entries,
            },
            count,
        ))
    }
}
