use super::{CodecError, Fraction, Text, digits, fraction};
use cloud_sdk::async_resource::AsyncResourceTimestamp;
use core::fmt;

const INVALID: CodecError = CodecError::InvalidTimestamp;
const EPOCH_DAY: i64 = 719_162;
const DAY: i64 = 86_400;

/// UTC instant in the protobuf year range 0001 through 9999.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub struct Timestamp {
    seconds: i64,
    nanos: u32,
}

impl Timestamp {
    /// Construct from floor Unix seconds and a positive or zero nanos adjustment.
    pub fn new(seconds: i64, nanos: u32) -> Result<Self, CodecError> {
        if !(-62_135_596_800..=253_402_300_799).contains(&seconds) || nanos >= 1_000_000_000 {
            return Err(INVALID);
        }
        Ok(Self { seconds, nanos })
    }

    /// Parse calendar-checked RFC 3339 with `Z` or `+/-HH:MM` and up to nine
    /// fractional digits. Reject leap seconds and offsets outside the UTC range.
    pub fn parse(value: &str) -> Result<Self, CodecError> {
        if !(20..=35).contains(&value.len()) || !value.is_ascii() {
            return Err(INVALID);
        }
        let (local, offset) = split_offset(value).ok_or(INVALID)?;
        if !(19..=29).contains(&local.len()) {
            return Err(INVALID);
        }
        let normalized = Text::format(format_args!("{local}Z"))?;
        AsyncResourceTimestamp::parse(normalized.as_str()).map_err(|_| INVALID)?;
        let nanos = match local.split_once('.') {
            None => 0,
            Some((_, n)) => fraction(n).ok_or(INVALID)?,
        };
        let seconds = local_seconds(local)
            .and_then(|s| s.checked_sub(offset))
            .ok_or(INVALID)?;
        Self::new(seconds, nanos)
    }

    /// Seconds since 1970-01-01 UTC, rounded down even before the epoch.
    #[must_use]
    pub const fn seconds(self) -> i64 {
        self.seconds
    }

    /// Nonnegative additional nanoseconds.
    #[must_use]
    pub const fn nanos(self) -> u32 {
        self.nanos
    }

    /// Emit the canonical UTC protobuf spelling.
    pub fn encode(self) -> Result<Text, CodecError> {
        let days = self
            .seconds
            .div_euclid(DAY)
            .checked_add(EPOCH_DAY)
            .ok_or(INVALID)?;
        let (year, month, day) = calendar_date(days).ok_or(INVALID)?;
        let time = self.seconds.rem_euclid(DAY);
        let hour = time / 3600;
        let minute = (time / 60) % 60;
        let second = time % 60;
        Text::format(format_args!(
            "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}{}Z",
            Fraction(self.nanos)
        ))
    }
}

impl fmt::Debug for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Timestamp([redacted])")
    }
}

fn split_offset(value: &str) -> Option<(&str, i64)> {
    if let Some(local) = value.strip_suffix('Z') {
        return Some((local, 0));
    }
    let (local, suffix) = value.split_at_checked(value.len().checked_sub(6)?)?;
    let hours = suffix.get(1..3)?;
    let minutes = suffix.get(4..)?;
    if !digits(hours) || !digits(minutes) || suffix.get(3..4)? != ":" {
        return None;
    }
    let hours = hours.parse::<i64>().ok()?;
    let minutes = minutes.parse::<i64>().ok()?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    let seconds = hours
        .checked_mul(3600)?
        .checked_add(minutes.checked_mul(60)?)?;
    match suffix.as_bytes().first()? {
        b'+' => Some((local, seconds)),
        b'-' => Some((local, seconds.checked_neg()?)),
        _ => None,
    }
}

// Day zero is 0001-01-01. The SDK has already checked the local calendar.
fn days_before_year(year: u32) -> Option<i64> {
    let past = i64::from(year.checked_sub(1)?);
    past.checked_mul(365)?
        .checked_add(past / 4)?
        .checked_sub(past / 100)?
        .checked_add(past / 400)
}

fn months(year: u32) -> [i64; 12] {
    let leap = year.is_multiple_of(400) || (year.is_multiple_of(4) && !year.is_multiple_of(100));
    [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ]
}

fn local_seconds(local: &str) -> Option<i64> {
    let year = local.get(..4)?.parse().ok()?;
    let month = local.get(5..7)?.parse::<usize>().ok()?;
    let day = local.get(8..10)?.parse::<i64>().ok()?;
    let hour = local.get(11..13)?.parse::<i64>().ok()?;
    let minute = local.get(14..16)?.parse::<i64>().ok()?;
    let second = local.get(17..19)?.parse::<i64>().ok()?;
    let elapsed = months(year)
        .into_iter()
        .take(month.checked_sub(1)?)
        .sum::<i64>();
    days_before_year(year)?
        .checked_add(elapsed)?
        .checked_add(day.checked_sub(1)?)?
        .checked_sub(EPOCH_DAY)?
        .checked_mul(DAY)?
        .checked_add(hour.checked_mul(3600)?)?
        .checked_add(minute.checked_mul(60)?)?
        .checked_add(second)
}

fn calendar_date(days: i64) -> Option<(u32, usize, i64)> {
    // At most fourteen comparisons, independent of distance from the epoch.
    let mut year = 1_u32;
    let mut high = 9999;
    while year < high {
        let mid = year.midpoint(high).checked_add(1)?;
        if days_before_year(mid)? <= days {
            year = mid;
        } else {
            high = mid.checked_sub(1)?;
        }
    }
    let mut day = days.checked_sub(days_before_year(year)?)?;
    for (index, length) in months(year).into_iter().enumerate() {
        if day < length {
            return Some((year, index.checked_add(1)?, day.checked_add(1)?));
        }
        day = day.checked_sub(length)?;
    }
    None
}
