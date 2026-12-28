use super::{
    Batch, Error, Format, MAX_BATCH_BYTES, MAX_LINE_BYTES,
    batch::{Storage, count},
};
use prost::encoding::{self, WireType};

/// One numeric Prometheus sample with Unix time in milliseconds.
#[derive(Clone, Copy)]
pub struct Sample {
    /// Unix milliseconds, not nanoseconds.
    pub timestamp_ms: i64,
    /// Exact IEEE-754 value, including any special staleness marker.
    pub value: f64,
}

/// A Remote Write v1 series. Labels must be sorted, unique and include __name__.
pub struct Series<'a> {
    /// Canonical labels, including metric identity.
    pub labels: &'a [(&'a str, &'a str)],
    /// Strictly increasing timestamps, with no silent sorting or deduplication.
    pub samples: &'a [Sample],
}

/// One Loki log record with optional structured metadata.
pub struct Entry<'a> {
    /// Unix time in nanoseconds.
    pub timestamp_ns: u64,
    /// Complete UTF-8 line. Never truncated.
    pub line: &'a str,
    /// Per-record string attributes, not stream labels.
    pub metadata: &'a [(&'a str, &'a str)],
}

/// A Loki stream. Record order is preserved.
pub struct LogStream<'a> {
    /// At most 15 unique sorted labels, not including per-record metadata.
    pub labels: &'a [(&'a str, &'a str)],
    /// Nonempty ordered sequence of log entries.
    pub entries: &'a [Entry<'a>],
}

pub(super) fn name(text: &str, metric: bool) -> bool {
    !text.is_empty()
        && text.len() <= 1024
        && text.bytes().enumerate().all(|(i, b)| {
            b.is_ascii_alphabetic()
                || b == b'_'
                || (metric && b == b':')
                || (i != 0 && b.is_ascii_digit())
        })
}

pub(super) fn label(key: &str, value: &str, metric: bool) -> Result<(), Error> {
    if !name(key, false)
        || value.is_empty()
        || value.len() > 2048
        || metric && key == "__name__" && !name(value, true)
    {
        return Err(Error::Label);
    }
    Ok(())
}

fn labels(pairs: &[(&str, &str)], metric: bool, max: usize) -> Result<(), Error> {
    if pairs.is_empty()
        || pairs.len() > max
        || metric && !pairs.iter().any(|(k, _)| *k == "__name__")
    {
        return Err(Error::Label);
    }
    let mut previous = "";
    for &(key, value) in pairs {
        label(key, value, metric)?;
        if previous >= key {
            return Err(Error::Label);
        }
        previous = key;
    }
    Ok(())
}

impl Batch {
    /// Build a Prometheus v1 WriteRequest and compress it as a Snappy block.
    /// Input references remain caller-owned; the SDK retains no label copies.
    pub fn remote_write(series: &[Series<'_>]) -> Result<Self, Error> {
        let mut items = 0;
        for stream in series {
            count(&mut items, stream.samples.len())?;
            labels(stream.labels, true, 65)?;
            if stream
                .samples
                .windows(2)
                .any(|p| matches!(p, [a,b] if a.timestamp_ms >= b.timestamp_ms))
            {
                return Err(Error::Time);
            }
        }
        build(Format::RemoteWrite, items, |request| {
            for stream in series {
                request.message(1, |out| {
                    for &(key, value) in stream.labels {
                        out.pair(1, key, value)?;
                    }
                    for sample in stream.samples {
                        out.message(2, |out| {
                            out.double(1, sample.value)?;
                            out.int64(2, sample.timestamp_ms)
                        })?;
                    }
                    Ok(())
                })?;
            }
            Ok(())
        })
    }

    /// Build a Loki PushRequest with binary timestamps, preserving structured
    /// metadata. Borrowed strings remain the caller's cleanup responsibility.
    pub fn loki(streams: &[LogStream<'_>]) -> Result<Self, Error> {
        let mut items = 0;
        for stream in streams {
            count(&mut items, stream.entries.len())?;
            labels(stream.labels, false, 15)?;
            for entry in stream.entries {
                if entry.line.len() > MAX_LINE_BYTES {
                    return Err(Error::Limit);
                }
                if entry.timestamp_ns > i64::MAX.unsigned_abs() {
                    return Err(Error::Time);
                }
                if !entry.metadata.is_empty() {
                    labels(entry.metadata, false, 128)?;
                }
            }
        }
        build(Format::LokiProtobuf, items, |request| {
            for stream in streams {
                request.message(1, |out| {
                    out.message(1, |out| serialize_labels(out, stream.labels))?;
                    for entry in stream.entries {
                        out.message(2, |out| {
                            out.message(1, |out| {
                                let timestamp =
                                    i64::try_from(entry.timestamp_ns).map_err(|_| Error::Time)?;
                                out.int64(1, timestamp / 1_000_000_000)?;
                                out.int64(2, timestamp % 1_000_000_000)
                            })?;
                            out.text(2, entry.line)?;
                            for &(key, value) in entry.metadata {
                                out.pair(3, key, value)?;
                            }
                            Ok(())
                        })?;
                    }
                    Ok(())
                })?;
            }
            Ok(())
        })
    }
}

fn serialize_labels(out: &mut Encoder<'_>, pairs: &[(&str, &str)]) -> Result<(), Error> {
    out.raw(b"{")?;
    for (index, &(key, value)) in pairs.iter().enumerate() {
        if index != 0 {
            out.raw(b",")?;
        }
        out.raw(key.as_bytes())?;
        out.raw(b"=\"")?;
        for b in value.bytes() {
            match b {
                b'"' => out.raw(b"\\\"")?,
                b'\\' => out.raw(b"\\\\")?,
                b'\n' => out.raw(b"\\n")?,
                b'\r' => out.raw(b"\\r")?,
                b'\t' => out.raw(b"\\t")?,
                0..=31 | 127 => return Err(Error::Label),
                _ => out.raw(&[b])?,
            }
        }
        out.raw(b"\"")?;
    }
    out.raw(b"}")
}

// Size first; prost only sees pre-checked destinations. No growing Vec can
// abandon a previous allocation containing labels or log lines.
fn build(
    format: Format,
    items: usize,
    emit: impl Fn(&mut Encoder<'_>) -> Result<(), Error>,
) -> Result<Batch, Error> {
    let len = measure(&emit)?;
    let mut buffer = Storage::new(len)?;
    let mut out = Encoder {
        bytes: Some(&mut buffer.0),
        pos: 0,
    };
    emit(&mut out)?;
    if out.pos != len {
        return Err(Error::Protobuf);
    }
    Batch::encode(format, &buffer.0, items)
}

fn measure(emit: impl Fn(&mut Encoder<'_>) -> Result<(), Error>) -> Result<usize, Error> {
    let mut out = Encoder {
        bytes: None,
        pos: 0,
    };
    emit(&mut out)?;
    Ok(out.pos)
}

struct Encoder<'a> {
    bytes: Option<&'a mut [u8]>,
    pos: usize,
}

impl Encoder<'_> {
    fn write(&mut self, n: usize, put: impl FnOnce(&mut &mut [u8])) -> Result<(), Error> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|n| *n <= MAX_BATCH_BYTES)
            .ok_or(Error::Limit)?;
        if let Some(bytes) = &mut self.bytes {
            let mut field = bytes.get_mut(self.pos..end).ok_or(Error::Protobuf)?;
            put(&mut field);
            if !field.is_empty() {
                return Err(Error::Protobuf);
            }
        }
        self.pos = end;
        Ok(())
    }

    fn raw(&mut self, input: &[u8]) -> Result<(), Error> {
        use prost::bytes::BufMut as _;
        self.write(input.len(), |out| out.put_slice(input))
    }

    fn int64(&mut self, tag: u32, value: i64) -> Result<(), Error> {
        use encoding::int64;
        self.write(int64::encoded_len(tag, &value), |out| {
            int64::encode(tag, &value, out)
        })
    }

    fn double(&mut self, tag: u32, value: f64) -> Result<(), Error> {
        use encoding::double;
        self.write(double::encoded_len(tag, &value), |out| {
            double::encode(tag, &value, out)
        })
    }

    fn delimiter(&mut self, tag: u32, n: usize) -> Result<(), Error> {
        let n = u64::try_from(n).map_err(|_| Error::Limit)?;
        self.write(
            encoding::key_len(tag).saturating_add(encoding::encoded_len_varint(n)),
            |out| {
                encoding::encode_key(tag, WireType::LengthDelimited, out);
                encoding::encode_varint(n, out);
            },
        )
    }

    fn message(
        &mut self,
        tag: u32,
        emit: impl Fn(&mut Encoder<'_>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let len = measure(&emit)?;
        self.delimiter(tag, len)?;
        if self.bytes.is_none() {
            return self.write(len, |_| {});
        }
        emit(self)
    }

    fn text(&mut self, tag: u32, value: &str) -> Result<(), Error> {
        self.delimiter(tag, value.len())?;
        self.raw(value.as_bytes())
    }

    fn pair(&mut self, tag: u32, key: &str, value: &str) -> Result<(), Error> {
        self.message(tag, |out| {
            out.text(1, key)?;
            out.text(2, value)
        })
    }
}
