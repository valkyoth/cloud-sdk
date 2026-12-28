use super::{CodecError, MAX_DEPTH, Schema};
use core::fmt;

/// Cardinality at one specific position in the XML tree.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Occurs {
    /// Exactly one.
    Required,
    /// Zero or one.
    Optional,
    /// Zero or more, subject to the document budget.
    Repeated,
    /// One or more, subject to the document budget.
    OneOrMore,
}

/// A named leaf or an element-only record. A record admits at most 64 distinct
/// child names. Cardinality is tracked separately for each record instance.
#[derive(Clone, Copy)]
pub struct Field<'a> {
    pub(super) name: &'a str,
    pub(super) children: Option<&'a [Field<'a>]>,
    pub(super) occurs: Occurs,
}

impl<'a> Field<'a> {
    /// A required UTF-8 text leaf; empty text is valid.
    #[must_use]
    pub const fn text(name: &'a str) -> Self {
        Self {
            name,
            children: None,
            occurs: Occurs::Required,
        }
    }

    /// A required record with exactly the declared child vocabulary.
    #[must_use]
    pub const fn record(name: &'a str, children: &'a [Self]) -> Self {
        Self {
            name,
            children: Some(children),
            occurs: Occurs::Required,
        }
    }

    /// Select child cardinality. The document root must remain required.
    #[must_use]
    pub const fn occurs(mut self, occurs: Occurs) -> Self {
        self.occurs = occurs;
        self
    }
}

impl fmt::Debug for Field<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Field([redacted])")
    }
}

pub(super) fn valid_name(name: &str) -> bool {
    name.len() <= 128
        && name
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

#[derive(Clone, Copy)]
pub(super) struct Frame<'a> {
    pub field: Field<'a>,
    pub index: usize,
    pub text_start: usize,
    seen: u64,
}

fn bit(index: usize) -> Result<u64, CodecError> {
    1_u64
        .checked_shl(u32::try_from(index).map_err(|_| CodecError::Limit)?)
        .ok_or(CodecError::Limit)
}

impl<'a> Frame<'a> {
    fn child(&mut self, name: &str) -> Result<Field<'a>, CodecError> {
        let fields = self.field.children.ok_or(CodecError::InvalidXml)?;
        let mut matched = fields
            .iter()
            .enumerate()
            .filter(|(_, field)| field.name == name);
        let (index, field) = matched.next().ok_or(CodecError::InvalidXml)?;
        let mask = bit(index)?;
        if matched.next().is_some()
            || (self.seen & mask != 0
                && matches!(field.occurs, Occurs::Required | Occurs::Optional))
        {
            return Err(CodecError::Duplicate);
        }
        self.seen |= mask;
        Ok(*field)
    }

    fn check_required(self) -> Result<(), CodecError> {
        for (index, field) in self.field.children.unwrap_or_default().iter().enumerate() {
            if matches!(field.occurs, Occurs::Required | Occurs::OneOrMore)
                && self.seen & bit(index)? == 0
            {
                return Err(CodecError::InvalidXml);
            }
        }
        Ok(())
    }
}

/// Iterative traversal shared by both directions, including duplicate checks.
pub(super) struct Stack<'a> {
    schema: Schema<'a>,
    frames: [Option<Frame<'a>>; MAX_DEPTH],
    depth: usize,
    pub count: usize,
}

impl<'a> Stack<'a> {
    pub fn new(schema: Schema<'a>) -> Self {
        Self {
            schema,
            frames: [None; MAX_DEPTH],
            depth: 0,
            count: 0,
        }
    }

    pub fn current(&mut self) -> Result<&mut Frame<'a>, CodecError> {
        let index = self.depth.checked_sub(1).ok_or(CodecError::InvalidXml)?;
        self.frames
            .get_mut(index)
            .and_then(Option::as_mut)
            .ok_or(CodecError::InvalidXml)
    }

    pub fn start(&mut self, name: &str) -> Result<Frame<'a>, CodecError> {
        if self.depth >= self.schema.limits.max_depth.min(MAX_DEPTH)
            || self.count >= self.schema.limits.max_elements
        {
            return Err(CodecError::Limit);
        }
        if !valid_name(name) {
            return Err(CodecError::InvalidXml);
        }
        let field = if self.count == 0 {
            if name != self.schema.root.name {
                return Err(CodecError::XmlBinding);
            }
            self.schema.root
        } else {
            self.current()?.child(name)?
        };
        if field.children.is_some_and(|c| c.len() > 64) {
            return Err(CodecError::Limit);
        }
        let frame = Frame {
            field,
            index: self.count,
            text_start: 0,
            seen: 0,
        };
        *self.frames.get_mut(self.depth).ok_or(CodecError::Limit)? = Some(frame);
        self.depth = self.depth.checked_add(1).ok_or(CodecError::Limit)?;
        self.count = self.count.checked_add(1).ok_or(CodecError::Limit)?;
        Ok(frame)
    }

    pub fn end(&mut self) -> Result<Frame<'a>, CodecError> {
        let frame = *self.current()?;
        frame.check_required()?;
        self.depth = self.depth.checked_sub(1).ok_or(CodecError::InvalidXml)?;
        Ok(frame)
    }

    pub fn finish(&self) -> Result<(), CodecError> {
        if self.count == 0 || self.depth != 0 {
            return Err(CodecError::InvalidXml);
        }
        Ok(())
    }
}
