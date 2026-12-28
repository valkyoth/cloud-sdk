use alloc::string::String;
use cloud_sdk_sanitization::sanitize_string;
use core::fmt::{self, Write};

use super::SigningError;

/// Reserve before copying sensitive bytes; never reallocate a populated buffer.
pub(super) struct Text {
    value: String,
    limit: usize,
}

impl Text {
    pub(super) fn new(limit: usize) -> Result<Self, SigningError> {
        let mut value = String::new();
        value
            .try_reserve_exact(limit)
            .map_err(|_| SigningError::Allocation)?;
        Ok(Self { value, limit })
    }

    pub(super) fn as_str(&self) -> &str {
        &self.value
    }

    pub(super) fn hex(&mut self, value: &[u8]) -> fmt::Result {
        for byte in value {
            write!(self, "{byte:02x}")?;
        }
        Ok(())
    }

    // Only canonical URI components, not application/x-www-form-urlencoded.
    pub(super) fn encode(&mut self, bytes: &[u8], path: bool) -> fmt::Result {
        for &byte in bytes {
            if byte.is_ascii_alphanumeric()
                || matches!(byte, b'-' | b'.' | b'_' | b'~')
                || path && byte == b'/'
            {
                self.write_char(char::from(byte))?;
            } else {
                write!(self, "%{byte:02X}")?;
            }
        }
        Ok(())
    }
}

impl Write for Text {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if text.len() > self.limit.saturating_sub(self.value.len()) {
            return Err(fmt::Error);
        }
        self.value.push_str(text);
        Ok(())
    }
}

impl Drop for Text {
    fn drop(&mut self) {
        sanitize_string(&mut self.value);
    }
}
