use cloud_sdk::authentication::UnixTime;
use core::fmt::Write;

use super::{SigningError, text::Text};

/// Maximum local lifetime for an authorization header, in seconds.
pub const HEADER_LIFETIME: u32 = 900;
/// Maximum lifetime of an S3 presigned URL, in seconds.
pub const MAX_PRESIGN_LIFETIME: u32 = 604_800;

pub(super) struct Window {
    pub(super) issued: UnixTime,
    pub(super) expires: UnixTime,
    timestamp: Text,
}

impl Window {
    pub(super) fn new(
        issued: UnixTime,
        presign: Option<u32>,
        deadline: Option<UnixTime>,
    ) -> Result<Self, SigningError> {
        let timestamp = utc(issued.as_seconds())?;
        let ttl = presign.unwrap_or(HEADER_LIFETIME);
        if !(1..=MAX_PRESIGN_LIFETIME).contains(&ttl) {
            return Err(SigningError::Expiry);
        }
        let mut expires = UnixTime::from_seconds(
            issued
                .as_seconds()
                .checked_add(u64::from(ttl))
                .ok_or(SigningError::Expiry)?,
        );
        if let Some(end) = deadline {
            if end <= issued {
                return Err(SigningError::Stale);
            }
            if presign.is_some() && end < expires {
                return Err(SigningError::Expiry);
            }
            expires = expires.min(end);
        }
        Ok(Self {
            issued,
            expires,
            timestamp,
        })
    }

    pub(super) fn timestamp(&self) -> &str {
        self.timestamp.as_str()
    }

    pub(super) fn date(&self) -> Result<&str, SigningError> {
        self.timestamp().get(..8).ok_or(SigningError::Timestamp)
    }

    pub(super) fn check(&self, now: UnixTime) -> Result<(), SigningError> {
        if now < self.issued || now >= self.expires {
            return Err(SigningError::Stale);
        }
        Ok(())
    }
}

fn leap(year: u64) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

fn utc(seconds: u64) -> Result<Text, SigningError> {
    if seconds > 253_402_300_799 {
        return Err(SigningError::Timestamp);
    }
    // Gregorian cycles repeat exactly every 400 years. At most 399 iterations.
    let days = seconds / 86_400;
    let mut year = 1970_u64.saturating_add((days / 146_097).saturating_mul(400));
    let mut remaining = days % 146_097;
    loop {
        let length = if leap(year) { 366 } else { 365 };
        if remaining < length {
            break;
        }
        remaining = remaining.saturating_sub(length);
        year = year.saturating_add(1);
    }
    let february = if leap(year) { 29 } else { 28 };
    let months = [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    for (month, length) in (1..=12).zip(months) {
        if remaining < length {
            let day = remaining.saturating_add(1);
            let mut value = Text::new(16)?;
            write!(
                value,
                "{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z",
                seconds / 3600 % 24,
                seconds / 60 % 60,
                seconds % 60
            )?;
            return Ok(value);
        }
        remaining = remaining.saturating_sub(length);
    }
    Err(SigningError::Timestamp)
}
