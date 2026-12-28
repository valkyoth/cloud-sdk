use super::{Encoding, Error, Format, jaeger, json, proto};
use alloc::vec::Vec;
use cloud_sdk_sanitization::{SecretBuffer, sanitize_bytes};
use core::fmt;

/// Local ceiling on both plain and transmitted bytes, not a per-second quota.
pub const MAX_BATCH_BYTES: usize = 4 * 1024 * 1024;
/// Local per-attempt limit on samples, log records, data points or spans.
pub const MAX_ITEMS: usize = 25_000;
/// Cockpit Loki rejects oversized log rows; never truncate them.
pub const MAX_LINE_BYTES: usize = 256 * 1024;

// Allocate once, before writing any sensitive bytes. Do not truncate before
// cleanup: compressed output may have unwritten or partially written tails.
pub(super) struct Storage(pub Vec<u8>);

impl Storage {
    pub fn new(size: usize) -> Result<Self, Error> {
        if size > MAX_BATCH_BYTES {
            return Err(Error::Limit);
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(size).map_err(|_| Error::Limit)?;
        bytes.resize(size, 0);
        Ok(Self(bytes))
    }
}

impl Drop for Storage {
    fn drop(&mut self) {
        sanitize_bytes(&mut self.0);
    }
}

/// Validated, non-cloneable record batch. Bytes are private and wiped on drop.
/// A batch is consumed by one proposal, including on failure or cancellation.
#[must_use]
pub struct Batch {
    format: Format,
    items: usize,
    plain: usize,
    wire: usize,
    storage: Storage,
}

impl Batch {
    /// Validate one plain, unframed request document. Clears the whole source
    /// on success or error. Pass no precompressed data; coding is applied once.
    pub fn from_uncompressed(format: Format, input: &mut [u8]) -> Result<Self, Error> {
        let guard = SecretBuffer::new(input);
        let bytes = guard.as_slice();
        if bytes.is_empty() {
            return Err(Error::Empty);
        }
        if bytes.len() > MAX_BATCH_BYTES {
            return Err(Error::Limit);
        }
        let items = match format {
            Format::Jaeger => jaeger::validate(bytes)?,
            Format::LokiJson(_)
            | Format::Otlp(_, Encoding::Json, _)
            | Format::Zipkin(Encoding::Json, _) => json::validate(format, bytes)?,
            _ => proto::validate(format, bytes)?,
        };
        Self::encode(format, bytes, items)
    }

    pub(super) fn encode(format: Format, bytes: &[u8], items: usize) -> Result<Self, Error> {
        if items == 0 || bytes.is_empty() {
            return Err(Error::Empty);
        }
        let plain = bytes.len();
        if items > MAX_ITEMS || plain > MAX_BATCH_BYTES {
            return Err(Error::Limit);
        }
        let (storage, wire) = if matches!(format, Format::RemoteWrite | Format::LokiProtobuf) {
            let capacity = plain.saturating_add(plain / 6).saturating_add(64);
            let mut out = Storage::new(capacity.min(MAX_BATCH_BYTES))?;
            let n =
                pacn::snappy::compress_block(bytes, &mut out.0).map_err(|_| Error::Compression)?;
            (out, n)
        } else if format.content_encoding() == Some("gzip") {
            gzip(bytes)?
        } else {
            let mut out = Storage::new(plain)?;
            out.0.copy_from_slice(bytes);
            (out, plain)
        };
        if wire == 0 || wire > storage.0.len() {
            return Err(Error::Compression);
        }
        Ok(Self {
            format,
            items,
            plain,
            wire,
            storage,
        })
    }

    /// The exact route and representation to be dispatched.
    #[must_use]
    pub const fn format(&self) -> Format {
        self.format
    }

    /// Samples, data points, log records or spans in this attempt.
    #[must_use]
    pub const fn items(&self) -> usize {
        self.items
    }

    /// Decoded length before any request compression.
    #[must_use]
    pub const fn uncompressed_len(&self) -> usize {
        self.plain
    }

    /// Exact declared length on the wire, without HTTP headers.
    #[must_use]
    pub const fn wire_len(&self) -> usize {
        self.wire
    }

    pub(super) fn bytes(&self) -> &[u8] {
        self.storage.0.get(..self.wire).unwrap_or_default()
    }
}

impl fmt::Debug for Batch {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Batch([redacted])")
    }
}

fn gzip(input: &[u8]) -> Result<(Storage, usize), Error> {
    let len = input.len();
    let capacity = len
        .saturating_add(len / 8)
        .saturating_add(1024)
        .min(MAX_BATCH_BYTES);
    let mut scratch = Storage::new(capacity)?;
    let mut out = Storage::new(capacity.saturating_add(18).min(MAX_BATCH_BYTES))?;
    let n = pacn::gzip::compress_gzip(
        input,
        &mut out.0,
        &mut scratch.0,
        pacn::deflate::SearchConfig::fast(),
    )
    .map_err(|_| Error::Compression)?;
    Ok((out, n))
}

pub(super) fn count(current: &mut usize, n: usize) -> Result<(), Error> {
    if n == 0 {
        return Err(Error::Empty);
    }
    *current = current
        .checked_add(n)
        .filter(|n| *n <= MAX_ITEMS)
        .ok_or(Error::Limit)?;
    Ok(())
}
