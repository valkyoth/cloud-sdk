use super::{Error, Observation, Permit};
use crate::credentials::CredentialError;
use cloud_sdk::{authentication::CredentialTimestamp, operation::PermitTimestamp};
use core::sync::atomic::{AtomicU32, Ordering};

/// Admission limits for the trusted adapter. Use the same caller clocks.
/// Apply both exclusive deadlines independently, including while blocked.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Deadline {
    /// Last permitted (inclusive) UTC second for handing off the upgrade.
    pub latest_handoff: PermitTimestamp,
    /// Exclusive overall UTC deadline.
    pub utc: PermitTimestamp,
    /// Exclusive overall monotonic deadline.
    pub monotonic: CredentialTimestamp,
}

pub(super) struct Window {
    pub(super) deadline: Deadline,
    first: Observation,
    elapsed_utc: AtomicU32,
    elapsed_mono: AtomicU32,
    start: u64,
    lookback: u64,
    expires: Option<CredentialTimestamp>,
}

impl Window {
    pub(super) fn new(permit: &Permit<'_, '_>, first: Observation) -> Result<Self, Error> {
        let issued = permit.validity.issued_at().as_seconds();
        let timeout = u64::from(permit.timeout);
        let add = |t: u64| t.checked_add(timeout).ok_or(Error::Deadline);
        let deadline = Deadline {
            latest_handoff: PermitTimestamp::from_seconds(
                issued.saturating_add(u64::from(permit.max_delay)),
            ),
            utc: PermitTimestamp::from_seconds(add(first.utc.as_seconds())?),
            monotonic: CredentialTimestamp::from_seconds(add(first.monotonic.as_seconds())?),
        };
        let window = Self {
            deadline,
            first,
            elapsed_utc: AtomicU32::new(0),
            elapsed_mono: AtomicU32::new(0),
            expires: permit.expires,
            start: permit.prepared.start / 1_000_000_000,
            lookback: u64::from(permit.prepared.limits.lookback_seconds),
        };
        window.check(first, true)?;
        if first.utc < permit.validity.issued_at()
            || deadline.utc > permit.validity.expires_at()
            || permit.expires.is_some_and(|t| deadline.monotonic > t)
        {
            return Err(Error::Deadline);
        }
        Ok(window)
    }

    pub(super) fn check(&self, now: Observation, opening: bool) -> Result<(), Error> {
        if now.cancelled {
            return Err(Error::Cancelled);
        }
        if self.expires.is_some_and(|end| now.monotonic >= end) {
            return Err(Error::Credential(CredentialError::Expired));
        }
        if now.monotonic >= self.deadline.monotonic
            || now.utc >= self.deadline.utc
            || opening && now.utc > self.deadline.latest_handoff
        {
            return Err(Error::Deadline);
        }
        if opening {
            let age = now
                .utc
                .as_seconds()
                .checked_sub(self.start)
                .ok_or(Error::Input)?;
            if age > self.lookback {
                return Err(Error::Limit);
            }
        }
        // The adapter and outer future share the same high-water marks.
        // Offsets fit in 60 seconds; no 64-bit atomics or lock needed.
        advance(
            &self.elapsed_utc,
            self.first.utc.as_seconds(),
            now.utc.as_seconds(),
        )?;
        advance(
            &self.elapsed_mono,
            self.first.monotonic.as_seconds(),
            now.monotonic.as_seconds(),
        )
    }
}

fn advance(mark: &AtomicU32, first: u64, now: u64) -> Result<(), Error> {
    let delta = now
        .checked_sub(first)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or(Error::Deadline)?;
    if mark.fetch_max(delta, Ordering::Relaxed) > delta {
        Err(Error::Deadline)
    } else {
        Ok(())
    }
}
