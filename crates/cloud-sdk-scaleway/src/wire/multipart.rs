//! Bounded multipart/form-data snapshots for buffered uploads.
//!
//! The caller chooses the boundary; no random source, filename lookup or
//! automatic retry is involved. Repeated parts retain their supplied order.
//!
//! ```
//! use cloud_sdk_scaleway::wire::multipart::{Limits, Multipart, Part};
//!
//! let parts = [Part::text("model", "example"),
//!              Part::file("file", "clip.wav", "audio/wav", b"RIFF")];
//! let limits = Limits { max_parts: 2, max_part_bytes: 128, max_body_bytes: 512 };
//! let form = Multipart::new("example-boundary", &parts, limits)?;
//! let mut header = [0; 100];
//! let mut bytes = [0; 512];
//! let content_type = form.content_type(&mut header)?;
//! let body = form.encode(&mut bytes)?;
//! assert_eq!(content_type.as_str()?, "multipart/form-data; boundary=example-boundary");
//! assert_eq!(body.as_bytes().len(), form.encoded_len());
//! # Ok::<(), cloud_sdk_scaleway::wire::CodecError>(())
//! ```

use super::{CodecError, Encoded};
use cloud_sdk::buffer::{SnapshotEncoder, measure_snapshot_bounded};
use core::fmt;

/// Limits applied before writing the first output byte.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    /// Maximum part count, additionally capped at 1024.
    pub max_parts: usize,
    /// Maximum raw data length for each individual field or upload.
    pub max_part_bytes: usize,
    /// Maximum encoded content length including headers and delimiters.
    pub max_body_bytes: usize,
}

/// One borrowed form field or file. Metadata is checked by [Multipart::new].
#[derive(Clone, Copy)]
pub struct Part<'a> {
    name: &'a str,
    bytes: &'a [u8],
    file: Option<(&'a str, &'a str)>,
}

impl<'a> Part<'a> {
    /// Add raw UTF-8 text without modifying embedded newlines.
    #[must_use]
    pub const fn text(name: &'a str, text: &'a str) -> Self {
        Self {
            name,
            bytes: text.as_bytes(),
            file: None,
        }
    }

    /// Add binary content, a single ASCII filename and a bare type/subtype.
    #[must_use]
    pub const fn file(
        name: &'a str,
        filename: &'a str,
        media_type: &'a str,
        bytes: &'a [u8],
    ) -> Self {
        Self {
            name,
            bytes,
            file: Some((filename, media_type)),
        }
    }

    fn validate(self, max_bytes: usize) -> Result<(), CodecError> {
        if self.bytes.len() > max_bytes || self.name.len() > 128 {
            return Err(CodecError::Limit);
        }
        if self.name.is_empty()
            || !self
                .name
                .bytes()
                .all(|b| simple(b) || matches!(b, b'[' | b']'))
        {
            return Err(CodecError::InvalidMultipart);
        }
        if let Some((filename, media)) = self.file {
            if filename.len() > 255 || media.len() > 127 {
                return Err(CodecError::Limit);
            }
            if filename.is_empty()
                || filename.starts_with('.')
                || !filename.bytes().all(simple)
                || !media
                    .split_once('/')
                    .is_some_and(|(ty, sub)| mime_token(ty) && mime_token(sub))
            {
                return Err(CodecError::InvalidMultipart);
            }
        }
        Ok(())
    }
}

impl fmt::Debug for Part<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Part([redacted])")
    }
}

fn simple(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')
}

fn mime_token(value: &str) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && value.bytes().all(|b| simple(b) || b == b'+')
}

/// A preflighted multipart/form-data body and its matching Content-Type.
#[derive(Clone, Copy)]
pub struct Multipart<'a> {
    boundary: &'a str,
    parts: &'a [Part<'a>],
    len: usize,
}

impl<'a> Multipart<'a> {
    /// Validate metadata and all payloads before writing. The boundary must
    /// contain 1..=70 ASCII letters, digits, dots, underscores or hyphens.
    pub fn new(
        boundary: &'a str,
        parts: &'a [Part<'a>],
        limits: Limits,
    ) -> Result<Self, CodecError> {
        if parts.is_empty()
            || boundary.is_empty()
            || boundary.len() > 70
            || !boundary.bytes().all(simple)
        {
            return Err(CodecError::InvalidMultipart);
        }
        if parts.len() > limits.max_parts.min(1024) {
            return Err(CodecError::Limit);
        }
        for part in parts {
            part.validate(limits.max_part_bytes)?;
        }
        let mut body = Self {
            boundary,
            parts,
            len: 0,
        };
        body.len =
            measure_snapshot_bounded(body, limits.max_body_bytes, CodecError::Limit, encode)?;

        // Reject even prefix matches after bare CR or LF for tolerant readers.
        // Perform the scan only after admitting the aggregate byte count.
        for part in parts {
            for line in part.bytes.split(|b| matches!(b, b'\r' | b'\n')) {
                if line
                    .strip_prefix(b"--")
                    .is_some_and(|rest| rest.starts_with(boundary.as_bytes()))
                {
                    return Err(CodecError::InvalidMultipart);
                }
            }
        }
        Ok(body)
    }

    /// Exact body Content-Length including the closing CRLF.
    #[must_use]
    pub const fn encoded_len(self) -> usize {
        self.len
    }

    /// Write the Content-Type value, including its validated boundary.
    pub fn content_type(self, output: &mut [u8]) -> Result<Encoded<'_>, CodecError> {
        Encoded::write(self.boundary, output, 100, |boundary, writer| {
            writer.string("multipart/form-data; boundary=")?;
            writer.string(boundary)
        })
    }

    /// Write the exact buffered body into caller storage.
    pub fn encode(self, output: &mut [u8]) -> Result<Encoded<'_>, CodecError> {
        Encoded::write(self, output, self.len, encode)
    }
}

impl fmt::Debug for Multipart<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Multipart([redacted])")
    }
}

fn encode(
    body: Multipart<'_>,
    writer: &mut SnapshotEncoder<'_, CodecError>,
) -> Result<(), CodecError> {
    for part in body.parts {
        writer.string("--")?;
        writer.string(body.boundary)?;
        writer.string("\r\nContent-Disposition: form-data; name=\"")?;
        writer.string(part.name)?;
        writer.byte(b'"')?;
        if let Some((filename, media)) = part.file {
            writer.string("; filename=\"")?;
            writer.string(filename)?;
            writer.string("\"\r\nContent-Type: ")?;
            writer.string(media)?;
        }
        writer.string("\r\n\r\n")?;
        writer.bytes(part.bytes)?;
        writer.string("\r\n")?;
    }
    writer.string("--")?;
    writer.string(body.boundary)?;
    writer.string("--\r\n")
}
