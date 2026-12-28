use crate::wire::xml::{Field, Item, Limits, Schema};
use alloc::vec::Vec;

use super::{
    Bytes, Error, Result, Text,
    text::reserve,
    xml::{DOCUMENT_LIMIT, NAMESPACE},
};

enum Token {
    Start(&'static str),
    Leaf(&'static str, Text),
    End,
}

// Owned tokens allow formatted numbers and timestamps without dangling
// borrows. Markup and escaping are exclusively handled by the shared codec.
pub(super) struct Document {
    tokens: Vec<Token>,
    bytes: usize,
}

impl Document {
    pub fn new(root: &'static str) -> Result<Self> {
        let mut this = Self {
            tokens: Vec::new(),
            bytes: 0,
        };
        this.start(root)?;
        Ok(this)
    }

    fn push(&mut self, token: Token) -> Result<()> {
        if self.tokens.len() >= 48_000 {
            return Err(Error::Limit);
        }
        self.tokens.try_reserve(1)?;
        self.tokens.push(token);
        Ok(())
    }

    pub fn start(&mut self, name: &'static str) -> Result<()> {
        self.push(Token::Start(name))
    }

    pub fn end(&mut self) -> Result<()> {
        self.push(Token::End)
    }

    pub fn leaf(&mut self, name: &'static str, value: &str) -> Result<()> {
        self.bytes = self.bytes.saturating_add(value.len());
        if self.bytes > DOCUMENT_LIMIT {
            return Err(Error::Limit);
        }
        self.push(Token::Leaf(name, Text::new(value)?))
    }

    pub fn number(&mut self, name: &'static str, number: u32) -> Result<()> {
        self.leaf(
            name,
            crate::wire::scalar::encode_u64(u64::from(number))?.as_str(),
        )
    }

    pub fn finish(mut self, field: Field<'_>) -> Result<Text> {
        self.end()?;
        let mut items = reserve(self.tokens.len())?;
        for token in &self.tokens {
            items.push(match token {
                Token::Start(n) => Item::Start(n),
                Token::Leaf(n, value) => Item::Text(n, value.as_str()),
                Token::End => Item::End,
            });
        }
        let limits = Limits {
            max_bytes: DOCUMENT_LIMIT,
            max_elements: 24_000,
            max_depth: 16,
            max_text_bytes: 64 * 1024,
        };
        let schema = Schema::new(field, Some(NAMESPACE), limits)?;
        let body = schema.body(&items).map_err(|_| Error::Input)?;
        let mut output = Bytes::zeroed(body.encoded_len())?;
        let encoded = body.encode(&mut output.0)?;
        Text::copy(encoded.as_str()?)
    }
}
