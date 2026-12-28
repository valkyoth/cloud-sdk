use alloc::{string::String, vec::Vec};
use cloud_sdk_sanitization::{sanitize_bytes, sanitize_string};
use core::fmt::{self, Write};

use super::{Error, Result};

/// Owned response text. Debug is redacted; the allocation is cleared on drop.
#[derive(Eq, PartialEq)]
pub struct Text(String);

impl Text {
    /// Copy bounded, unescaped model text into redacted storage. Each
    /// operation performs additional field-specific checks before encoding.
    pub fn new(value: &str) -> Result<Self> {
        if value.len() > 64 * 1024 || value.chars().any(char::is_control) {
            return Err(Error::Input);
        }
        Self::copy(value)
    }

    pub(super) fn copy(value: &str) -> Result<Self> {
        let mut buffer = String::new();
        buffer.try_reserve_exact(value.len())?;
        buffer.push_str(value);
        Ok(Self(buffer))
    }

    /// Access sensitive text explicitly.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Text([redacted])")
    }
}

impl Drop for Text {
    fn drop(&mut self) {
        sanitize_string(&mut self.0);
    }
}

pub(super) struct Build(pub Text, usize);

impl Build {
    pub fn new(limit: usize) -> Self {
        Self(Text(String::new()), limit)
    }

    pub fn component(&mut self, input: &str, path: bool) -> Result<()> {
        for b in input.bytes() {
            if b.is_ascii_alphanumeric()
                || matches!(b, b'-' | b'.' | b'_' | b'~')
                || path && b == b'/'
            {
                self.write_char(char::from(b))?;
            } else {
                write!(self, "%{b:02X}")?;
            }
        }
        Ok(())
    }
}

impl Write for Build {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        let old = &self.0.0;
        let size = old.len().checked_add(value.len()).ok_or(fmt::Error)?;
        if size > self.1 {
            return Err(fmt::Error);
        }
        if size > old.capacity() {
            // Do not reallocate live sensitive bytes without clearing the old copy.
            let mut next = String::new();
            let reserve = size
                .max(old.capacity().saturating_mul(2))
                .max(32)
                .min(self.1);
            next.try_reserve_exact(reserve).map_err(|_| fmt::Error)?;
            next.push_str(old);
            self.0 = Text(next);
        }
        self.0.0.push_str(value);
        Ok(())
    }
}

/// Owned binary data. Debug is redacted and the bytes are cleared on drop.
pub struct Bytes(pub(super) Vec<u8>);

impl Bytes {
    pub(super) fn zeroed(size: usize) -> Result<Self> {
        let mut data = Vec::new();
        data.try_reserve_exact(size)?;
        data.resize(size, 0);
        Ok(Self(data))
    }

    /// Access the exact bytes without UTF-8 conversion.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl Drop for Bytes {
    fn drop(&mut self) {
        sanitize_bytes(&mut self.0);
    }
}

impl fmt::Debug for Bytes {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Bytes([redacted])")
    }
}

pub(super) fn reserve<T>(count: usize) -> Result<Vec<T>> {
    let mut items = Vec::new();
    items.try_reserve_exact(count)?;
    Ok(items)
}

pub(super) fn bounded(value: &str, max: usize) -> Result<()> {
    if value.is_empty() || value.len() > max || value.chars().any(char::is_control) {
        return Err(Error::Input);
    }
    Ok(())
}
