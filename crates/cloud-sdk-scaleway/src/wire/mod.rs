//! Shared, bounded wire codecs. Service code supplies the schema and limits.
//!
//! Wire errors carry no response text. Inputs stay caller-owned. Protocol features
//! are independent; even the XML tokenizer runs without an allocator.

use core::fmt;

#[cfg(feature = "aws-query")]
pub mod aws_query;
#[cfg(feature = "alloc")]
pub mod json;
#[cfg(feature = "multipart")]
pub mod multipart;
pub mod scalar;
#[cfg(feature = "sse")]
pub mod sse;
#[cfg(feature = "xml")]
pub mod xml;

#[cfg(any(feature = "xml", feature = "aws-query", feature = "multipart"))]
mod output;
#[cfg(any(feature = "xml", feature = "aws-query", feature = "multipart"))]
pub use output::Encoded;

/// A wire validation or capacity failure. Never includes untrusted payloads.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CodecError {
    /// Fallible protected or structural storage allocation failed.
    Allocation,
    /// Malformed JSON or wrong JSON type for the selected binding.
    InvalidJson,
    /// An input, output, or structural budget was exceeded.
    Limit,
    /// Caller-provided storage cannot hold the result.
    BufferTooSmall,
    /// A text field contained malformed UTF-8.
    InvalidUtf8,
    /// The input did not represent an exact, in-range integer.
    InvalidInteger,
    /// Currency syntax or the units/nanos combination was invalid.
    InvalidMoney,
    /// Invalid protobuf duration.
    InvalidDuration,
    /// Invalid timestamp or out-of-range UTC instant.
    InvalidTimestamp,
    /// The response was required to have zero bytes.
    UnexpectedBody,
    /// A response enum token was malformed.
    InvalidVariant,
    /// An AWS Query action, version, or parameter name was invalid.
    InvalidQuery,
    /// An unexpected duplicate or ambiguous ordering was encountered.
    Duplicate,
    /// Multipart metadata was malformed or conflicted with the framing.
    InvalidMultipart,
    /// The XML document did not match the admitted grammar.
    InvalidXml,
    /// The XML root or namespace did not match the expected binding.
    XmlBinding,
    /// A bounded decoder received an incomplete frame at EOF.
    Truncated,
    /// Decoding cannot resume after failure or finalization.
    Closed,
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Allocation => "wire allocation failed",
            Self::InvalidJson => "invalid JSON structure",
            Self::Limit => "wire limit exceeded",
            Self::BufferTooSmall => "wire buffer too small",
            Self::InvalidUtf8 => "invalid wire UTF-8",
            Self::InvalidInteger => "invalid wire integer",
            Self::InvalidMoney => "invalid money value",
            Self::InvalidDuration => "invalid duration",
            Self::InvalidTimestamp => "invalid timestamp",
            Self::UnexpectedBody => "expected an empty response",
            Self::InvalidVariant => "invalid response variant",
            Self::InvalidQuery => "invalid AWS Query field",
            Self::Duplicate => "duplicate or ambiguous wire field",
            Self::InvalidMultipart => "invalid multipart framing",
            Self::InvalidXml => "invalid XML structure",
            Self::XmlBinding => "unexpected XML root or namespace",
            Self::Truncated => "incomplete wire frame",
            Self::Closed => "wire decoder closed",
        })
    }
}

impl core::error::Error for CodecError {}

/// Require an exactly empty body, not whitespace, a NUL or a serialized null.
pub fn empty_response(bytes: &[u8]) -> Result<(), CodecError> {
    if bytes.is_empty() {
        Ok(())
    } else {
        Err(CodecError::UnexpectedBody)
    }
}

/// A response-only enum value. Unknown values never select a known behavior.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Variant<'a, T> {
    /// An exact, case-sensitive match from the operation's allowlist.
    Known(T),
    /// An unrecognized token retained by reference, for observation only.
    Unknown(&'a str),
}

impl<'a, T: Copy> Variant<'a, T> {
    /// Match a bounded nonempty token without trimming or case folding.
    pub fn parse(
        token: &'a str,
        known: &[(&str, T)],
        max_bytes: usize,
    ) -> Result<Self, CodecError> {
        if token.len() > max_bytes {
            return Err(CodecError::Limit);
        }
        if token.is_empty() || token.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(CodecError::InvalidVariant);
        }
        let mut matches = known.iter().filter(|(name, _)| *name == token);
        let Some((_, value)) = matches.next() else {
            return Ok(Self::Unknown(token));
        };
        if matches.next().is_some() {
            return Err(CodecError::Duplicate);
        }
        Ok(Self::Known(*value))
    }
}

impl<T> fmt::Debug for Variant<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Variant([redacted])")
    }
}
