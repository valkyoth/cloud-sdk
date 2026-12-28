use super::{CodecError, Encoded, Schema, schema::Stack, text::escape};
use cloud_sdk::buffer::{SnapshotEncoder, measure_snapshot_bounded};
use core::fmt;

/// One ordered XML request item. There is deliberately no raw-markup variant.
#[derive(Clone, Copy)]
pub enum Item<'a> {
    /// Start a record matching this field name.
    Start(&'a str),
    /// A complete leaf, with unescaped UTF-8 content.
    Text(&'a str, &'a str),
    /// Close the current record; its name comes from the validated stack.
    End,
}

impl fmt::Debug for Item<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Item([redacted])")
    }
}

/// A schema-checked XML request, created with [Schema::body].
#[derive(Clone, Copy)]
pub struct Body<'a> {
    schema: Schema<'a>,
    items: &'a [Item<'a>],
    len: usize,
}

impl<'a> Body<'a> {
    pub(super) fn new(schema: Schema<'a>, items: &'a [Item<'a>]) -> Result<Self, CodecError> {
        let mut body = Self {
            schema,
            items,
            len: 0,
        };
        body.len =
            measure_snapshot_bounded(body, schema.limits.max_bytes, CodecError::Limit, encode)?;
        Ok(body)
    }

    /// Exact escaped Content-Length.
    #[must_use]
    pub const fn encoded_len(self) -> usize {
        self.len
    }

    /// Encode into caller-provided storage. Every text leaf is escaped.
    pub fn encode(self, output: &mut [u8]) -> Result<Encoded<'_>, CodecError> {
        Encoded::write(self, output, self.len, encode)
    }
}

impl fmt::Debug for Body<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Body([redacted])")
    }
}

fn encode(body: Body<'_>, writer: &mut SnapshotEncoder<'_, CodecError>) -> Result<(), CodecError> {
    let mut stack = Stack::new(body.schema);
    for &item in body.items {
        let (name, value) = match item {
            Item::Start(name) => (name, None),
            Item::Text(name, value) => (name, Some(value)),
            Item::End => {
                close(stack.end()?.field.name, writer)?;
                continue;
            }
        };
        let frame = stack.start(name)?;
        if frame.field.children.is_some() == value.is_some() {
            return Err(CodecError::InvalidXml);
        }
        writer.byte(b'<')?;
        writer.string(name)?;
        if frame.index == 0
            && let Some(uri) = body.schema.namespace
        {
            writer.string(" xmlns=\"")?;
            writer.string(uri)?;
            writer.byte(b'"')?;
        }
        writer.byte(b'>')?;
        if let Some(value) = value {
            if value.len() > body.schema.limits.max_text_bytes {
                return Err(CodecError::Limit);
            }
            escape(value, writer)?;
            close(stack.end()?.field.name, writer)?;
        }
    }
    stack.finish()
}

fn close(name: &str, writer: &mut SnapshotEncoder<'_, CodecError>) -> Result<(), CodecError> {
    writer.string("</")?;
    writer.string(name)?;
    writer.byte(b'>')
}
