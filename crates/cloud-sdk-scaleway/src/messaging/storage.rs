use super::Error;
use alloc::{string::String, vec::Vec};
use cloud_sdk_sanitization::sanitize_string;
use core::fmt::{self, Write};

/// Bounded, immutable response text, redacted in Debug and cleared on drop.
/// A caller copying text inside [Protected::with_text] owns the cleanup of
/// that copy. The input XML buffer is separately owned by the transport.
pub struct Protected(String);

impl Protected {
    pub(crate) fn new(value: &str, max: usize) -> Result<Self, Error> {
        if value.len() > max {
            return Err(Error::Limit);
        }
        Ok(Self(copy(value)?))
    }

    pub(crate) fn from_owned(value: String) -> Self {
        Self(value)
    }

    pub(crate) fn raw(&self) -> &str {
        &self.0
    }

    /// Borrow text only for the duration of a caller-supplied closure.
    pub fn with_text<T>(&self, inspect: impl FnOnce(&str) -> T) -> T {
        inspect(&self.0)
    }
}

impl fmt::Debug for Protected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Protected([redacted])")
    }
}

impl Drop for Protected {
    fn drop(&mut self) {
        sanitize_string(&mut self.0);
    }
}

pub(crate) fn copy(value: &str) -> Result<String, Error> {
    let mut text = String::new();
    text.try_reserve_exact(value.len())
        .map_err(|_| Error::Allocation)?;
    text.push_str(value);
    Ok(text)
}

pub(crate) fn push<T>(out: &mut Vec<T>, value: T, max: usize) -> Result<(), Error> {
    if out.len() >= max {
        return Err(Error::Limit);
    }
    out.try_reserve(1).map_err(|_| Error::Allocation)?;
    out.push(value);
    Ok(())
}

struct Writer {
    value: String,
    max: usize,
}

impl Write for Writer {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if self
            .value
            .len()
            .checked_add(text.len())
            .is_none_or(|n| n > self.max)
        {
            return Err(fmt::Error);
        }
        self.value.push_str(text);
        Ok(())
    }
}

// Only use with validated identifiers, numeric fields and static format strings.
pub(crate) fn render(args: fmt::Arguments<'_>, max: usize) -> Result<String, Error> {
    let mut writer = Writer {
        value: String::new(),
        max,
    };
    writer
        .value
        .try_reserve_exact(max)
        .map_err(|_| Error::Allocation)?;
    writer.write_fmt(args).map_err(|_| Error::Limit)?;
    Ok(writer.value)
}
