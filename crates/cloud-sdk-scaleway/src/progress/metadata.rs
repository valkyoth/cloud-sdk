use cloud_sdk::rate_limit::{
    DelaySeconds, QuotaBucket, QuotaBucketId, QuotaBuckets, QuotaReset, RetryAfter,
    WallClockTimestamp,
};
use cloud_sdk::transport::ResponseHeaders;

use super::{ProgressError, RateScope};

const RETRY_AFTER: &str = "retry-after";
const REQUESTS: [&str; 3] = [
    "x-ratelimit-limit-requests",
    "x-ratelimit-remaining-requests",
    "x-ratelimit-reset-requests",
];
const TOKENS: [&str; 3] = [
    "x-ratelimit-limit-tokens",
    "x-ratelimit-remaining-tokens",
    "x-ratelimit-reset-tokens",
];

/// Response-header semantics selected by the operation, never by the peer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RateHeaders {
    /// Standard HTTP `Retry-After` only.
    RetryAfterOnly,
    /// Generative APIs serverless request and token buckets plus `Retry-After`.
    Generative,
}

impl RateHeaders {
    /// Names for the prepared response retention policy. The operation must
    /// additionally retain any required pagination headers.
    #[must_use]
    pub const fn names(self) -> &'static [&'static str] {
        const GENERATIVE: [&str; 7] = {
            let [limit, left, reset] = REQUESTS;
            let [token_limit, token_left, token_reset] = TOKENS;
            [
                RETRY_AFTER,
                limit,
                left,
                reset,
                token_limit,
                token_left,
                token_reset,
            ]
        };
        match self {
            Self::RetryAfterOnly => &[RETRY_AFTER],
            Self::Generative => &GENERATIVE,
        }
    }
}

pub(super) fn decimal(bytes: &[u8]) -> Result<u64, ProgressError> {
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return Err(ProgressError::InvalidHeader);
    }
    core::str::from_utf8(bytes)
        .ok()
        .and_then(|text| text.parse().ok())
        .ok_or(ProgressError::InvalidHeader)
}

/// Exact relative reset time in milliseconds. No bare number is implicitly
/// interpreted as either a duration or an absolute timestamp.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ResetDuration(u64);

impl ResetDuration {
    /// Parses integer milliseconds or seconds with up to three fractional
    /// digits. Rejects overflow, signs, mixed units and loss of precision.
    pub fn parse(bytes: &[u8]) -> Result<Self, ProgressError> {
        if let Some(ms) = bytes.strip_suffix(b"ms") {
            return decimal(ms).map(Self);
        }
        let seconds = bytes
            .strip_suffix(b"s")
            .ok_or(ProgressError::InvalidHeader)?;
        let mut parts = seconds.split(|byte| *byte == b'.');
        let whole = decimal(parts.next().unwrap_or_default())?;
        let fraction = match parts.next() {
            None => 0,
            Some(digits) => {
                let factor = match digits.len() {
                    1 => 100,
                    2 => 10,
                    3 => 1,
                    _ => return Err(ProgressError::InvalidHeader),
                };
                decimal(digits)?
                    .checked_mul(factor)
                    .ok_or(ProgressError::InvalidHeader)?
            }
        };
        if parts.next().is_some() {
            return Err(ProgressError::InvalidHeader);
        }
        whole
            .checked_mul(1000)
            .and_then(|ms| ms.checked_add(fraction))
            .map(Self)
            .ok_or(ProgressError::InvalidHeader)
    }

    /// Returns exact milliseconds, including subsecond resets.
    #[must_use]
    pub const fn milliseconds(self) -> u64 {
        self.0
    }
}

/// Compact checked bucket. The whole-second neutral view rounds upward only.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RateBucket {
    id: QuotaBucketId,
    limit: u64,
    remaining: u64,
    reset: ResetDuration,
}

impl RateBucket {
    /// Returns the provider limit.
    #[must_use]
    pub const fn limit(self) -> u64 {
        self.limit
    }

    /// Returns the provider's reported remaining units.
    #[must_use]
    pub const fn remaining(self) -> u64 {
        self.remaining
    }

    /// Returns the exact relative reset duration.
    #[must_use]
    pub const fn reset(self) -> ResetDuration {
        self.reset
    }

    fn as_quota(self) -> Result<QuotaBucket, ProgressError> {
        let reset = QuotaReset::After(DelaySeconds::new(self.reset.0.div_ceil(1000)));
        Ok(QuotaBucket::new(
            self.id,
            self.limit,
            self.remaining,
            reset,
        )?)
    }
}

/// One response's throttle evidence, bound to its trusted rate partition.
/// This is metadata, not permission to replay the request.
#[derive(Debug)]
pub struct RateMetadata<'a> {
    pub(super) scope: RateScope<'a>,
    pub(super) wall: WallClockTimestamp,
    retry_after: Option<RetryAfter>,
    requests: Option<RateBucket>,
    tokens: Option<RateBucket>,
}

impl<'a> RateMetadata<'a> {
    /// Parses only the selected header families. Each quota triplet is
    /// independently optional, but partial or incoherent triplets fail closed.
    pub fn from_headers(
        scope: RateScope<'a>,
        profile: RateHeaders,
        headers: &ResponseHeaders<'_>,
        wall: WallClockTimestamp,
    ) -> Result<Self, ProgressError> {
        let retry_after = headers
            .get(RETRY_AFTER)
            .map(|header| RetryAfter::parse(header.value(), wall))
            .transpose()
            .map_err(ProgressError::RetryAfter)?;
        let (requests, tokens) = match profile {
            RateHeaders::RetryAfterOnly => (None, None),
            RateHeaders::Generative => (
                bucket(headers, b"requests", REQUESTS)?,
                bucket(headers, b"tokens", TOKENS)?,
            ),
        };
        Ok(Self {
            scope,
            wall,
            retry_after,
            requests,
            tokens,
        })
    }

    /// Returns parsed HTTP delay-seconds or HTTP-date, if retained.
    #[must_use]
    pub const fn retry_after(&self) -> Option<RetryAfter> {
        self.retry_after
    }

    /// Returns the request bucket, when present.
    #[must_use]
    pub const fn requests(&self) -> Option<RateBucket> {
        self.requests
    }

    /// Returns the combined input/output token bucket, when present.
    #[must_use]
    pub const fn tokens(&self) -> Option<RateBucket> {
        self.tokens
    }

    /// Materializes neutral whole-second buckets, rounding resets up.
    pub fn to_quota_buckets(&self) -> Result<QuotaBuckets, ProgressError> {
        let mut quotas = QuotaBuckets::new();
        for bucket in [self.requests, self.tokens].into_iter().flatten() {
            quotas.try_push(bucket.as_quota()?)?;
        }
        Ok(quotas)
    }

    pub(super) fn exhausted_delay(&self) -> Option<u64> {
        [self.requests, self.tokens]
            .into_iter()
            .flatten()
            .filter(|bucket| bucket.remaining == 0)
            .map(|bucket| bucket.reset.0)
            .max()
    }
}

fn bucket(
    headers: &ResponseHeaders<'_>,
    id: &[u8],
    names: [&str; 3],
) -> Result<Option<RateBucket>, ProgressError> {
    let [limit, remaining, reset] = names.map(|name| headers.get(name).map(|h| h.value()));
    match (limit, remaining, reset) {
        (None, None, None) => Ok(None),
        (Some(limit), Some(remaining), Some(reset)) => {
            let bucket = RateBucket {
                id: QuotaBucketId::new(id)?,
                limit: decimal(limit)?,
                remaining: decimal(remaining)?,
                reset: ResetDuration::parse(reset)?,
            };
            bucket.as_quota()?;
            Ok(Some(bucket))
        }
        _ => Err(ProgressError::InvalidHeader),
    }
}
