use alloc::vec::Vec;
use cloud_sdk::transport::{
    HeaderName, MAX_HEADER_VALUE_BYTES, MAX_REQUEST_HEADER_BYTES, MAX_REQUEST_HEADERS,
    RequestHeaders,
};
use core::fmt::{self, Write};

use super::{SigningError, text::Text};

/// One wire header. Treat all exposed values as sensitive, including Authorization.
pub struct WireHeader<'a> {
    name: HeaderName<'a>,
    value: Value<'a>,
}

enum Value<'a> {
    Prepared(&'a str),
    Generated(Text),
}

impl WireHeader<'_> {
    /// Returns the field name. Names compare case-insensitively.
    #[must_use]
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Exposes the value only for dispatch on the validated origin.
    #[must_use]
    pub fn value(&self) -> &str {
        match &self.value {
            Value::Prepared(value) => value,
            Value::Generated(value) => value.as_str(),
        }
    }

    fn lower_name(&self, out: &mut Text) -> fmt::Result {
        for byte in self.name().bytes() {
            out.write_char(char::from(byte.to_ascii_lowercase()))?;
        }
        Ok(())
    }
}

impl fmt::Debug for WireHeader<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WireHeader([redacted])")
    }
}

pub(super) struct Headers<'a> {
    entries: Vec<WireHeader<'a>>,
    size: usize,
}

impl<'a> Headers<'a> {
    pub(super) fn new(headers: RequestHeaders<'a>, host: &'a str) -> Result<Self, SigningError> {
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(MAX_REQUEST_HEADERS)
            .map_err(|_| SigningError::Allocation)?;
        let mut result = Self { entries, size: 0 };
        result.insert("host", Value::Prepared(host))?;
        for entry in headers.as_slice() {
            let name = entry.name().as_str();
            let value = entry.value().as_str();
            if forbidden(name)
                || (name.eq_ignore_ascii_case("content-encoding")
                    && value
                        .split(',')
                        .any(|item| item.trim().eq_ignore_ascii_case("aws-chunked")))
            {
                return Err(SigningError::Header);
            }
            result.insert(name, Value::Prepared(value))?;
        }
        Ok(result)
    }

    pub(super) fn entries(&self) -> &[WireHeader<'a>] {
        &self.entries
    }

    pub(super) fn encoded_len(&self) -> usize {
        self.size
    }

    pub(super) fn generate(&mut self, name: &'static str, value: Text) -> Result<(), SigningError> {
        self.insert(name, Value::Generated(value))
    }

    pub(super) fn fixed(
        &mut self,
        name: &'static str,
        value: &'static str,
    ) -> Result<(), SigningError> {
        self.insert(name, Value::Prepared(value))
    }

    fn insert(&mut self, name: &'a str, value: Value<'a>) -> Result<(), SigningError> {
        let name = HeaderName::new(name).map_err(|_| SigningError::Header)?;
        if self.entries.iter().any(|entry| entry.name == name) {
            return Err(SigningError::Header);
        }
        let entry = WireHeader { name, value };
        self.size = self
            .size
            .saturating_add(entry.name().len())
            .saturating_add(entry.value().len())
            .saturating_add(4);
        if self.size > MAX_REQUEST_HEADER_BYTES
            || self.entries.len() >= MAX_REQUEST_HEADERS
            || entry.value().len() > MAX_HEADER_VALUE_BYTES
        {
            return Err(SigningError::Limit);
        }
        self.entries.push(entry);
        Ok(())
    }

    pub(super) fn signed_names(&mut self) -> Result<Text, SigningError> {
        self.entries.sort_unstable_by_key(|entry| entry.name);
        let mut names = Text::new(self.size)?;
        for (index, entry) in self.entries.iter().enumerate() {
            if index != 0 {
                names.write_char(';')?;
            }
            entry.lower_name(&mut names)?;
        }
        Ok(names)
    }

    pub(super) fn canonical(&self, out: &mut Text) -> fmt::Result {
        for entry in &self.entries {
            entry.lower_name(out)?;
            out.write_char(':')?;
            for (index, word) in entry.value().split_ascii_whitespace().enumerate() {
                if index != 0 {
                    out.write_char(' ')?;
                }
                out.write_str(word)?;
            }
            out.write_char('\n')?;
        }
        Ok(())
    }
}

fn forbidden(name: &str) -> bool {
    [
        "date",
        "cookie",
        "x-auth-token",
        "x-amzn-trace-id",
        "x-http-method-override",
        "x-amz-date",
        "x-amz-security-token",
        "x-amz-content-sha256",
        "x-amz-decoded-content-length",
        "x-amz-trailer",
        "x-amz-trailer-signature",
        "x-amz-region-set",
        "x-amz-credential",
        "x-amz-algorithm",
        "x-amz-signedheaders",
        "x-amz-signature",
        "x-amz-expires",
    ]
    .iter()
    .any(|reserved| name.eq_ignore_ascii_case(reserved))
}
