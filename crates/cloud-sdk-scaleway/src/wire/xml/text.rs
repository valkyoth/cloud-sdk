use super::{CodecError, Encoded};
use cloud_sdk::buffer::{SnapshotEncoder, measure_snapshot_bounded};
use core::fmt;
use xmlparser::{Reference, Stream, Token, Tokenizer, XmlCharExt};

type Writer<'a> = SnapshotEncoder<'a, CodecError>;

/// A validated text leaf. References are resolved once, never recursively.
#[derive(Clone, Copy)]
pub struct Value<'a> {
    fragment: &'a str,
    len: usize,
}

impl<'a> Value<'a> {
    pub(super) fn new(fragment: &'a str, limit: usize) -> Result<Self, CodecError> {
        let len = measure_snapshot_bounded(fragment, limit, CodecError::Limit, decode)?;
        Ok(Self { fragment, len })
    }

    /// Exact decoded UTF-8 byte length.
    #[must_use]
    pub const fn decoded_len(self) -> usize {
        self.len
    }

    /// Borrow text directly when no reference, CDATA or newline processing
    /// is needed. Otherwise call [Self::decode].
    #[must_use]
    pub fn plain(self) -> Option<&'a str> {
        (!self.fragment.contains(['<', '&', '\r'])).then_some(self.fragment)
    }

    /// Decode character references and CDATA into protected caller storage.
    pub fn decode(self, output: &mut [u8]) -> Result<Encoded<'_>, CodecError> {
        Encoded::write(self.fragment, output, self.len, decode)
    }
}

impl fmt::Debug for Value<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Value([redacted])")
    }
}

fn decode(fragment: &str, writer: &mut Writer<'_>) -> Result<(), CodecError> {
    for token in Tokenizer::from_fragment(fragment, 0..fragment.len()) {
        match token.map_err(|_| CodecError::InvalidXml)? {
            Token::Text { text } => characters(text.as_str(), true, writer)?,
            Token::Cdata { text, .. } => characters(text.as_str(), false, writer)?,
            _ => return Err(CodecError::InvalidXml),
        }
    }
    Ok(())
}

fn characters(text: &str, entities: bool, writer: &mut Writer<'_>) -> Result<(), CodecError> {
    let mut stream = Stream::from(text);
    while !stream.at_end() {
        let run = stream
            .consume_chars(|_, c| c != '\r' && (!entities || c != '&'))
            .map_err(|_| CodecError::InvalidXml)?;
        writer.string(run.as_str())?;
        if stream.try_consume_byte(b'\r') {
            stream.try_consume_byte(b'\n');
            writer.byte(b'\n')?;
        } else if !stream.at_end() {
            let start = stream.pos();
            let Reference::Char(ch) = stream
                .consume_reference()
                .map_err(|_| CodecError::InvalidXml)?
            else {
                return Err(CodecError::InvalidXml);
            };
            // xmlparser maps out-of-range scalars and surrogates to U+FFFD.
            // Accept that character only when the reference actually says so.
            if ch == '\u{fffd}' && !is_replacement(stream.slice_back(start).as_str()) {
                return Err(CodecError::InvalidXml);
            }
            writer.string(ch.encode_utf8(&mut [0; 4]))?;
        }
    }
    Ok(())
}

fn is_replacement(reference: &str) -> bool {
    let Some(number) = reference
        .strip_prefix("&#")
        .and_then(|v| v.strip_suffix(';'))
    else {
        return false;
    };
    match number.strip_prefix('x') {
        Some(hex) => u32::from_str_radix(hex, 16) == Ok(0xfffd),
        None => number.parse::<u32>() == Ok(0xfffd),
    }
}

pub(super) fn escape(value: &str, writer: &mut Writer<'_>) -> Result<(), CodecError> {
    for ch in value.chars() {
        let mut bytes = [0; 4];
        writer.string(match ch {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\'' => "&apos;",
            '\r' => "&#13;",
            c if c.is_xml_char() => c.encode_utf8(&mut bytes),
            _ => return Err(CodecError::InvalidXml),
        })?;
    }
    Ok(())
}
