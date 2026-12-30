//! Response-only JSON. Names, numbers and text have cleanup-owned backing storage.
//!
//! Use typed operation decoders for actual responses. A decoded document carries
//! no status, origin, authorization, schema conformance or retry information.
//! Source bytes and any copies made inside inspection callbacks remain caller-owned.

use super::CodecError;
use alloc::vec::Vec;
use cloud_sdk_sanitization::SecretString;
use core::fmt;

mod decode;
pub use decode::decode;

pub(crate) const MAX_JSON_VALUES: usize = 32_768;

/// JSON kind without numeric/string coercions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// Explicit null rather than an absent field.
    Null,
    /// Boolean literal.
    Boolean,
    /// Original lexical number.
    Number,
    /// UTF-8 string.
    Text,
    /// Ordered collection.
    Array,
    /// Unique field names, in wire order.
    Object,
}

enum Node {
    Null,
    Boolean(bool),
    Text(SecretString),
    Number(SecretString),
    Array(Vec<Value>),
    Object(Vec<(SecretString, Value)>),
}

/// Protected observation of a JSON value, never a request body or a permit.
///
/// String views cannot escape the callback by reference:
///
/// ```compile_fail
/// # use cloud_sdk_scaleway::wire::json::Value;
/// fn escape(value: &Value) -> &str {
///     value.with_text(|s| s).unwrap()
/// }
/// ```
pub struct Value(Node);

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Value([redacted])")
    }
}

impl Value {
    /// Inspect the kind without revealing data.
    #[must_use]
    pub const fn kind(&self) -> Kind {
        match self.0 {
            Node::Null => Kind::Null,
            Node::Boolean(_) => Kind::Boolean,
            Node::Number(_) => Kind::Number,
            Node::Text(_) => Kind::Text,
            Node::Object(_) => Kind::Object,
            Node::Array(_) => Kind::Array,
        }
    }

    /// Access a boolean without interpreting numbers or strings.
    pub fn boolean(&self) -> Result<bool, CodecError> {
        match self.0 {
            Node::Boolean(value) => Ok(value),
            _ => Err(CodecError::InvalidJson),
        }
    }

    /// Inspect string text without creating an intermediate owned string.
    pub fn with_text<T>(&self, callback: impl FnOnce(&str) -> T) -> Result<T, CodecError> {
        let Node::Text(value) = &self.0 else {
            return Err(CodecError::InvalidJson);
        };
        value
            .try_with_secret(callback)
            .map_err(|_| CodecError::InvalidUtf8)
    }

    /// Inspect the exact JSON number spelling without rounding it.
    pub fn with_number<T>(&self, callback: impl FnOnce(&str) -> T) -> Result<T, CodecError> {
        let Node::Number(value) = &self.0 else {
            return Err(CodecError::InvalidJson);
        };
        value
            .try_with_secret(callback)
            .map_err(|_| CodecError::InvalidUtf8)
    }

    /// Decode an unquoted, nonnegative JSON integer, never truncating a fraction.
    pub fn unsigned(&self) -> Result<u64, CodecError> {
        self.with_number(|value| value.parse().map_err(|_| CodecError::InvalidInteger))?
    }

    /// Decode an unquoted, signed JSON integer.
    pub fn signed(&self) -> Result<i64, CodecError> {
        self.with_number(|value| value.parse().map_err(|_| CodecError::InvalidInteger))?
    }

    /// An array, without coercing singleton objects or nulls.
    pub fn array(&self) -> Result<&[Self], CodecError> {
        let Node::Array(items) = &self.0 else {
            return Err(CodecError::InvalidJson);
        };
        Ok(items)
    }

    /// Lookup preserving absent versus explicit null.
    pub fn get(&self, key: &str) -> Result<Option<&Self>, CodecError> {
        let Node::Object(pairs) = &self.0 else {
            return Err(CodecError::InvalidJson);
        };
        for (name, value) in pairs {
            if name
                .try_with_secret(|name| name == key)
                .map_err(|_| CodecError::InvalidUtf8)?
            {
                return Ok(Some(value));
            }
        }
        Ok(None)
    }

    /// Require presence; nullability is a separate schema constraint.
    pub fn required(&self, key: &str) -> Result<&Self, CodecError> {
        self.get(key)?.ok_or(CodecError::InvalidJson)
    }

    /// Enumerate fields without copying protected names. Stops at the first error.
    pub fn visit_fields<'a>(
        &'a self,
        mut callback: impl FnMut(&str, &'a Self) -> Result<(), CodecError>,
    ) -> Result<(), CodecError> {
        let Node::Object(pairs) = &self.0 else {
            return Err(CodecError::InvalidJson);
        };
        for (key, node) in pairs {
            key.try_with_secret(|key| callback(key, node))
                .map_err(|_| CodecError::InvalidUtf8)??;
        }
        Ok(())
    }
}
