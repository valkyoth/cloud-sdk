//! Allocation-free scalars for service-specific decoders and request writers.
//!
//! Numeric strings are parsed after unquoting, without an intermediate float.
//! Encoded text excludes surrounding quotes. No clock or locale is consulted.
//!
//! ```
//! use cloud_sdk_scaleway::wire::scalar::{Money, Timestamp, encode_i64};
//!
//! let value = Money::parse("EUR", "-9007199254740993", -1)?;
//! assert_eq!(encode_i64(value.units())?.as_str(), "-9007199254740993");
//! let time = Timestamp::parse("1970-01-01T01:00:00.5+01:00")?;
//! assert_eq!(time.encode()?.as_str(), "1970-01-01T00:00:00.500Z");
//! # Ok::<(), cloud_sdk_scaleway::wire::CodecError>(())
//! ```

use super::CodecError;
use cloud_sdk_sanitization::sanitize_bytes;
use core::fmt::{self, Write};

mod duration;
mod integer;
mod timestamp;

pub use duration::Duration;
pub use integer::{encode_i64, encode_u64, parse_i32, parse_i64, parse_u32, parse_u64};
pub use timestamp::Timestamp;

/// Stack-owned canonical scalar spelling. Clears its backing storage on drop.
pub struct Text {
    bytes: [u8; 30],
    len: usize,
}

impl Text {
    fn format(args: fmt::Arguments<'_>) -> Result<Self, CodecError> {
        let mut text = Self {
            bytes: [0; 30],
            len: 0,
        };
        Writer(&mut text)
            .write_fmt(args)
            .map_err(|_| CodecError::BufferTooSmall)?;
        Ok(text)
    }

    /// Borrow the encoded scalar without exposing it through diagnostics.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.bytes
            .get(..self.len)
            .and_then(|b| core::str::from_utf8(b).ok())
            .unwrap_or_default()
    }
}

struct Writer<'a>(&'a mut Text);

impl Write for Writer<'_> {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        let end = self.0.len.checked_add(value.len()).ok_or(fmt::Error)?;
        self.0
            .bytes
            .get_mut(self.0.len..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(value.as_bytes());
        self.0.len = end;
        Ok(())
    }
}

impl Drop for Text {
    fn drop(&mut self) {
        sanitize_bytes(&mut self.bytes);
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Text([redacted])")
    }
}

/// A google.type.Money value. No currency conversion or rounding is implicit.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Money {
    currency: [u8; 3],
    units: i64,
    nanos: i32,
}

impl Money {
    /// Check three uppercase ASCII currency letters and signed nanounits.
    /// The operation supplies any narrower currency allowlist.
    pub fn new(currency: &str, units: i64, nanos: i32) -> Result<Self, CodecError> {
        let currency: [u8; 3] = currency
            .as_bytes()
            .try_into()
            .map_err(|_| CodecError::InvalidMoney)?;
        if !currency.iter().all(u8::is_ascii_uppercase) || !signed_nanos(units, nanos) {
            return Err(CodecError::InvalidMoney);
        }
        Ok(Self {
            currency,
            units,
            nanos,
        })
    }

    /// Parse the units field as an exact int64 string.
    pub fn parse(currency: &str, units: &str, nanos: i32) -> Result<Self, CodecError> {
        Self::new(currency, parse_i64(units)?, nanos)
    }

    /// The three-letter code, without normalization.
    #[must_use]
    pub fn currency_code(&self) -> &str {
        core::str::from_utf8(&self.currency).unwrap_or_default()
    }

    /// Signed whole units.
    #[must_use]
    pub const fn units(self) -> i64 {
        self.units
    }

    /// Signed billionths in -999999999..=999999999.
    #[must_use]
    pub const fn nanos(self) -> i32 {
        self.nanos
    }
}

impl fmt::Debug for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Money([redacted])")
    }
}

fn signed_nanos(units: i64, nanos: i32) -> bool {
    nanos.unsigned_abs() < 1_000_000_000
        && !matches!((units.signum(), nanos.signum()), (1, -1) | (-1, 1))
}

fn digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|d| d.is_ascii_digit())
}

fn fraction(value: &str) -> Option<u32> {
    if !digits(value) || value.len() > 9 {
        return None;
    }
    let power = 9_u32.checked_sub(u32::try_from(value.len()).ok()?)?;
    value
        .parse::<u32>()
        .ok()?
        .checked_mul(10_u32.checked_pow(power)?)
}

// Used only inside the private formatter. Externally Debug remains redacted.
struct Fraction(u32);

impl fmt::Display for Fraction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            0 => Ok(()),
            n if n.is_multiple_of(1_000_000) => write!(f, ".{:03}", n / 1_000_000),
            n if n.is_multiple_of(1_000) => write!(f, ".{:06}", n / 1_000),
            n => write!(f, ".{n:09}"),
        }
    }
}
