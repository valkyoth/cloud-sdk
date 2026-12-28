use super::{CodecError, Schema, Value, schema::Stack};
use core::fmt;
use xmlparser::{ElementEnd, Token, Tokenizer, XmlByteExt};

/// One caller-owned index entry per document element. Payloads stay borrowed.
#[derive(Clone, Copy)]
pub struct Slot<'a> {
    name: &'a str,
    value: Option<Value<'a>>,
    descendant_count: usize,
}

impl Slot<'_> {
    /// Initial storage for a new parse, e.g. `[Slot::EMPTY; 32]`.
    pub const EMPTY: Self = Self {
        name: "",
        value: None,
        descendant_count: 0,
    };
}

/// A checked XML element, borrowing the index and original input.
#[derive(Clone, Copy)]
pub struct Element<'s, 'i> {
    entry: Slot<'i>,
    descendants: &'s [Slot<'i>],
}

impl<'s, 'i> Element<'s, 'i> {
    /// Exact local name in the schema's namespace.
    #[must_use]
    pub const fn name(self) -> &'i str {
        self.entry.name
    }

    /// The leaf value, including an empty value; records have no text.
    #[must_use]
    pub const fn value(self) -> Option<Value<'i>> {
        self.entry.value
    }

    /// Direct children in document order, skipping each child's subtree.
    #[must_use]
    pub fn children(self) -> Children<'s, 'i> {
        Children {
            remaining: self.descendants,
        }
    }

    /// Find a single direct child. Reject multiple matches even for a list.
    pub fn single(self, name: &str) -> Result<Option<Self>, CodecError> {
        let mut matches = self.children().filter(|item| item.name() == name);
        let first = matches.next();
        if matches.next().is_some() {
            return Err(CodecError::Duplicate);
        }
        Ok(first)
    }
}

impl fmt::Debug for Element<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Element([redacted])")
    }
}

/// Direct-child iterator. Traversal never reparses XML.
pub struct Children<'s, 'i> {
    remaining: &'s [Slot<'i>],
}

impl<'s, 'i> Iterator for Children<'s, 'i> {
    type Item = Element<'s, 'i>;

    fn next(&mut self) -> Option<Self::Item> {
        let (entry, rest) = self.remaining.split_first()?;
        let (descendants, remaining) = rest.split_at_checked(entry.descendant_count)?;
        self.remaining = remaining;
        Some(Element {
            entry: *entry,
            descendants,
        })
    }
}

pub(super) fn parse<'s, 'i>(
    schema: Schema<'_>,
    bytes: &'i [u8],
    slots: &'s mut [Slot<'i>],
) -> Result<Element<'s, 'i>, CodecError> {
    if bytes.len() > schema.limits.max_bytes {
        return Err(CodecError::Limit);
    }
    let input = core::str::from_utf8(bytes).map_err(|_| CodecError::InvalidUtf8)?;
    let mut stack = Stack::new(schema);
    let mut namespace_seen = false;
    for token in Tokenizer::from(input) {
        match token.map_err(|_| CodecError::InvalidXml)? {
            Token::Declaration {
                version, encoding, ..
            } if version.as_str() == "1.0"
                && encoding.is_none_or(|enc| enc.as_str().eq_ignore_ascii_case("UTF-8")) => {}
            Token::ElementStart {
                prefix,
                local,
                span,
            } => {
                if !prefix.is_empty() || span.as_str().starts_with("<:") {
                    return Err(CodecError::XmlBinding);
                }
                let frame = stack.start(local.as_str())?;
                let slot = slots
                    .get_mut(frame.index)
                    .ok_or(CodecError::BufferTooSmall)?;
                *slot = Slot {
                    name: local.as_str(),
                    ..Slot::EMPTY
                };
            }
            Token::Attribute {
                prefix,
                local,
                value,
                span,
            } => {
                if stack.count != 1
                    || !prefix.is_empty()
                    || local.as_str() != "xmlns"
                    || !span.as_str().starts_with("xmlns")
                    || schema.namespace != Some(value.as_str())
                {
                    return Err(CodecError::XmlBinding);
                }
                if namespace_seen {
                    return Err(CodecError::Duplicate);
                }
                namespace_seen = true;
            }
            Token::ElementEnd { end, span } => {
                if namespace_seen != schema.namespace.is_some() {
                    return Err(CodecError::XmlBinding);
                }
                match end {
                    ElementEnd::Open => {
                        stack.current()?.text_start = span.end();
                        continue;
                    }
                    ElementEnd::Empty => stack.current()?.text_start = span.start(),
                    ElementEnd::Close(prefix, name) => {
                        if !prefix.is_empty() || span.as_str().starts_with("</:") {
                            return Err(CodecError::XmlBinding);
                        }
                        if stack.current()?.field.name != name.as_str() {
                            return Err(CodecError::InvalidXml);
                        }
                    }
                }
                let frame = stack.end()?;
                let slot = slots
                    .get_mut(frame.index)
                    .ok_or(CodecError::BufferTooSmall)?;
                slot.descendant_count = stack
                    .count
                    .checked_sub(frame.index)
                    .and_then(|n| n.checked_sub(1))
                    .ok_or(CodecError::InvalidXml)?;
                if frame.field.children.is_none() {
                    let fragment = input
                        .get(frame.text_start..span.start())
                        .ok_or(CodecError::InvalidXml)?;
                    slot.value = Some(Value::new(fragment, schema.limits.max_text_bytes)?);
                }
            }
            Token::Text { text } => {
                if stack.current()?.field.children.is_some()
                    && !text.bytes().all(|b| b.is_xml_space())
                {
                    return Err(CodecError::InvalidXml);
                }
            }
            Token::Cdata { .. } if stack.current()?.field.children.is_none() => {}
            // DTDs (including external identifiers), processing instructions,
            // comments, non-UTF-8 declarations and record CDATA are not admitted.
            _ => return Err(CodecError::InvalidXml),
        }
    }
    let count = stack.count;
    stack.finish()?;
    let entries = slots.get(..count).ok_or(CodecError::BufferTooSmall)?;
    Children { remaining: entries }
        .next()
        .ok_or(CodecError::InvalidXml)
}
