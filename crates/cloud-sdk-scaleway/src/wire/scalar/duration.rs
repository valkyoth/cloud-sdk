use super::{CodecError, Fraction, Text, digits, fraction, signed_nanos};
use core::fmt;

/// A signed protobuf duration, including negative fractions of a second.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub struct Duration {
    seconds: i64,
    nanos: i32,
}

impl Duration {
    /// Validate the protobuf seconds range and consistent signed nanoseconds.
    pub fn new(seconds: i64, nanos: i32) -> Result<Self, CodecError> {
        if seconds.unsigned_abs() > 315_576_000_000 || !signed_nanos(seconds, nanos) {
            return Err(CodecError::InvalidDuration);
        }
        Ok(Self { seconds, nanos })
    }

    /// Parse `[-]seconds[.1-9 digits]s` without rounding.
    pub fn parse(value: &str) -> Result<Self, CodecError> {
        let error = CodecError::InvalidDuration;
        if value.len() > 24 {
            return Err(error);
        }
        let number = value.strip_suffix('s').ok_or(error)?;
        let magnitude = number.strip_prefix('-').unwrap_or(number);
        let (whole, fractional) = match magnitude.split_once('.') {
            Some((whole, part)) => (whole, fraction(part).ok_or(error)?),
            None => (magnitude, 0),
        };
        if !digits(whole) || (whole.starts_with('0') && whole.len() != 1) {
            return Err(error);
        }
        let seconds = whole.parse::<i64>().map_err(|_| error)?;
        let nanos = i32::try_from(fractional).map_err(|_| error)?;
        if number.starts_with('-') {
            Self::new(
                seconds.checked_neg().ok_or(error)?,
                nanos.checked_neg().ok_or(error)?,
            )
        } else {
            Self::new(seconds, nanos)
        }
    }

    /// Whole seconds, truncated toward zero.
    #[must_use]
    pub const fn seconds(self) -> i64 {
        self.seconds
    }

    /// Signed nanosecond adjustment to the whole seconds.
    #[must_use]
    pub const fn nanos(self) -> i32 {
        self.nanos
    }

    /// Emit the canonical protobuf spelling, including the seconds suffix.
    pub fn encode(self) -> Result<Text, CodecError> {
        let sign = if self.seconds < 0 || self.nanos < 0 {
            "-"
        } else {
            ""
        };
        Text::format(format_args!(
            "{sign}{}{}s",
            self.seconds.unsigned_abs(),
            Fraction(self.nanos.unsigned_abs())
        ))
    }
}

impl fmt::Debug for Duration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Duration([redacted])")
    }
}
