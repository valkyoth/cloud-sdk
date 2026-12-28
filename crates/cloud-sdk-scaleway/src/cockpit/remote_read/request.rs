use super::{Bounds, Error, MAX_LABELS, METRIC, Response, Source, TARGET, label};
use crate::endpoint::CockpitKind;
use cloud_sdk::{
    buffer::{SnapshotEncoder, encode_snapshot, measure_snapshot, measure_snapshot_bounded},
    transport::RequestTarget,
};
use cloud_sdk_sanitization::{SecretBoxBytes, SecretBuffer};
use core::fmt;
use pacn::snappy::{SnappyError, compress_block};
use prost::encoding::{WireType, encode_key, encode_varint, encoded_len_varint, key_len};

/// Closed literal matcher. Missing labels compare as an empty string.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Matcher<'a> {
    pub(super) name: &'a str,
    pub(super) value: &'a str,
    pub(super) negate: bool,
}

impl<'a> Matcher<'a> {
    /// Select equality (including the required exact `__name__`).
    #[must_use]
    pub const fn equal(name: &'a str, value: &'a str) -> Self {
        Self {
            name,
            value,
            negate: false,
        }
    }

    /// Select inequality, for ordinary labels only.
    #[must_use]
    pub const fn not_equal(name: &'a str, value: &'a str) -> Self {
        Self {
            name,
            value,
            negate: true,
        }
    }
}

/// One inclusive, nonnegative Unix millisecond interval. Matchers must
/// be strictly ordered by name and include an exact metric name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Query<'a> {
    /// Earliest allowed sample timestamp.
    pub start_ms: i64,
    /// Latest allowed sample timestamp.
    pub end_ms: i64,
    /// Up to 64 conjunction terms; validated on preparation.
    pub matchers: &'a [Matcher<'a>],
}

fn check(queries: &[Query<'_>], bounds: Bounds) -> Result<(), Error> {
    bounds.check()?;
    if queries.is_empty() {
        return Err(Error::Invalid);
    }
    if queries.len() > 16 {
        return Err(Error::Limit);
    }
    let mut remaining = bounds.span_seconds.checked_mul(1000).ok_or(Error::Limit)?;
    for (i, q) in queries.iter().enumerate() {
        if q.matchers.len() > MAX_LABELS {
            return Err(Error::Limit);
        }
        let start = u64::try_from(q.start_ms).map_err(|_| Error::Invalid)?;
        let end = u64::try_from(q.end_ms).map_err(|_| Error::Invalid)?;
        let width = end.checked_sub(start).ok_or(Error::Invalid)?;
        remaining = remaining.checked_sub(width).ok_or(Error::Limit)?;
        let mut previous = None;
        let mut metric = false;
        for matcher in q.matchers {
            label(matcher.name, matcher.value)?;
            if previous.is_some_and(|p| p >= matcher.name) {
                return Err(Error::Label);
            }
            previous = Some(matcher.name);
            if matcher.name == METRIC {
                metric = !matcher.negate;
            }
        }
        if !metric {
            return Err(Error::Label);
        }
        if queries.iter().take(i).any(|prior| prior == q) {
            return Err(Error::Invalid);
        }
    }
    Ok(())
}

type Writer<'a> = SnapshotEncoder<'a, Error>;

// Prost's low-level encoders require infallible capacity. Every legal field
// key fits in five bytes and every u64 in ten, independent of caller storage.
fn key(w: &mut Writer<'_>, field: u32, kind: WireType) -> Result<(), Error> {
    let mut buf = [0; 5];
    encode_key(field, kind, &mut buf.as_mut_slice());
    w.bytes(buf.get(..key_len(field)).ok_or(Error::Limit)?)
}

fn number(w: &mut Writer<'_>, value: u64) -> Result<(), Error> {
    let mut buf = [0; 10];
    encode_varint(value, &mut buf.as_mut_slice());
    w.bytes(buf.get(..encoded_len_varint(value)).ok_or(Error::Limit)?)
}

fn length(w: &mut Writer<'_>, field: u32, len: usize) -> Result<(), Error> {
    key(w, field, WireType::LengthDelimited)?;
    number(w, u64::try_from(len).map_err(|_| Error::Limit)?)
}

fn encode_matcher(m: Matcher<'_>, w: &mut Writer<'_>) -> Result<(), Error> {
    // EQ is the proto3 default. NEQ is 1.
    if m.negate {
        key(w, 1, WireType::Varint)?;
        number(w, 1)?;
    }
    length(w, 2, m.name.len())?;
    w.string(m.name)?;
    if !m.value.is_empty() {
        length(w, 3, m.value.len())?;
        w.string(m.value)?;
    }
    Ok(())
}

fn encode_query(q: Query<'_>, w: &mut Writer<'_>) -> Result<(), Error> {
    for (field, time) in [(1, q.start_ms), (2, q.end_ms)] {
        if time != 0 {
            key(w, field, WireType::Varint)?;
            number(w, u64::try_from(time).map_err(|_| Error::Invalid)?)?;
        }
    }
    for &m in q.matchers {
        length(w, 3, measure_snapshot(m, Error::Limit, encode_matcher)?)?;
        encode_matcher(m, w)?;
    }
    Ok(())
}

fn encode(queries: &[Query<'_>], w: &mut Writer<'_>) -> Result<(), Error> {
    for &q in queries {
        length(w, 1, measure_snapshot(q, Error::Limit, encode_query)?)?;
        encode_query(q, w)?;
    }
    // Explicit packed [SAMPLES], never STREAMED_XOR_CHUNKS.
    length(w, 2, 1)?;
    number(w, 0)
}

/// Exact source, selection and protected Snappy request. No replacement
/// headers, URL, body or credentials. Drop clears all supplied storage.
#[must_use]
pub struct Prepared<'a> {
    pub(super) source: Source<'a>,
    pub(super) bounds: Bounds,
    pub(super) queries: &'a [Query<'a>],
    storage: SecretBuffer<'a>,
    len: usize,
}

impl<'a> Prepared<'a> {
    /// Prepare 1..=16 queries. Both protobuf and compressed form must fit
    /// `bounds.request_bytes` including the fixed path. Compression may grow.
    pub fn new(
        source: Source<'a>,
        queries: &'a [Query<'a>],
        bounds: Bounds,
        storage: &'a mut [u8],
    ) -> Result<Self, Error> {
        let mut storage = SecretBuffer::new(storage);
        if source.kind() != CockpitKind::Metrics {
            return Err(Error::Scope);
        }
        source
            .destination(&mut [0; 253])?
            .bind(Self::route()?)
            .map_err(|_| Error::Scope)?;
        check(queries, bounds)?;
        let max = bounds
            .request_bytes
            .checked_sub(TARGET.len())
            .ok_or(Error::Limit)?;
        let size = measure_snapshot_bounded(queries, max, Error::Limit, encode)?;
        let mut proto = SecretBoxBytes::try_zeroed(size, max).map_err(|_| Error::Allocation)?;
        let capacity = storage.as_slice().len().min(max);
        let output = storage
            .as_mut_slice()
            .get_mut(..capacity)
            .ok_or(Error::Limit)?;
        let len = proto.with_secret_mut(|buf| {
            if encode_snapshot(queries, buf, Error::Limit, encode)? != size {
                return Err(Error::Invalid);
            }
            compress_block(buf, output).map_err(|cause| match cause {
                SnappyError::OutputTooSmall | SnappyError::InputTooLarge => Error::Limit,
                other => Error::Snappy(other),
            })
        })?;
        Ok(Self {
            source,
            queries,
            bounds,
            storage,
            len,
        })
    }

    pub(super) fn route() -> Result<RequestTarget<'static>, Error> {
        RequestTarget::new(TARGET).map_err(|_| Error::Invalid)
    }

    pub(super) fn body(&self) -> Result<&[u8], Error> {
        self.storage
            .as_slice()
            .get(..self.len)
            .ok_or(Error::Invalid)
    }

    /// Number of ordered query results required.
    #[must_use]
    pub const fn query_count(&self) -> usize {
        self.queries.len()
    }

    /// Exact compressed length, not including the path.
    #[must_use]
    pub const fn body_len(&self) -> usize {
        self.len
    }

    /// Check an offline Snappy body against this selection. This consumes
    /// the request but does not attest any HTTP status or remote origin.
    pub fn decode_block(self, block: &[u8]) -> Result<Response, Error> {
        super::decode::block(&self, block)
    }
}

impl fmt::Debug for Prepared<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RemoteRead([redacted])")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_ordered_packed_samples_omits_default_scalars_and_no_hints() -> Result<(), Error> {
        let metric = Matcher::equal("__name__", "a");
        let queries = [
            Query {
                start_ms: 0,
                end_ms: 0,
                matchers: &[metric, Matcher::not_equal("z", "")],
            },
            Query {
                start_ms: 128,
                end_ms: 1024,
                matchers: &[metric],
            },
        ];
        check(&queries, Bounds::default())?;
        let expected = b"\x0a\x16\x1a\x0d\x12\x08__name__\x1a\x01a\x1a\x05\x08\x01\x12\x01z\
            \x0a\x15\x08\x80\x01\x10\x80\x08\x1a\x0d\x12\x08__name__\x1a\x01a\x12\x01\x00";
        let mut output = [0; 128];
        let len = encode_snapshot(queries.as_slice(), &mut output, Error::Limit, encode)?;
        assert_eq!(output.get(..len), Some(expected.as_slice()));
        Ok(())
    }
}
