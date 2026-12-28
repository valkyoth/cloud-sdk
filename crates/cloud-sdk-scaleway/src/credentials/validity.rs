use cloud_sdk::authentication::{CredentialLifetime, CredentialLifetimeState, CredentialTimestamp};
use core::sync::atomic::{AtomicU32, Ordering};

use super::CredentialError;

/// One shared monotonic observation per expiring generation. Track elapsed
/// seconds (bounded by the neutral u32 duration), not a 64-bit platform clock.
pub(super) struct Validity {
    pub(super) lifetime: Option<CredentialLifetime>,
    elapsed: AtomicU32,
}

impl Validity {
    pub(super) fn new(
        lifetime: Option<CredentialLifetime>,
        now: CredentialTimestamp,
    ) -> Result<Self, CredentialError> {
        let value = Self {
            lifetime,
            elapsed: AtomicU32::new(0),
        };
        value.check(now)?;
        Ok(value)
    }

    pub(super) fn replacement(
        &self,
        lifetime: Option<CredentialLifetime>,
        now: CredentialTimestamp,
    ) -> Result<Self, CredentialError> {
        if self.lifetime.is_some() != lifetime.is_some() {
            return Err(CredentialError::LifetimeModeChanged);
        }
        if let Some(previous) = self.lifetime
            && elapsed(previous, now)? < self.elapsed.load(Ordering::Acquire)
        {
            return Err(CredentialError::ClockRollback);
        }
        Self::new(lifetime, now)
    }

    pub(super) fn check(&self, now: CredentialTimestamp) -> Result<(), CredentialError> {
        let Some(lifetime) = self.lifetime else {
            return Ok(());
        };
        let seconds = elapsed(lifetime, now)?;
        let previous = self.elapsed.fetch_max(seconds, Ordering::AcqRel);
        if seconds < previous {
            return Err(CredentialError::ClockRollback);
        }
        match lifetime.state_at(now) {
            CredentialLifetimeState::ClockRollback => Err(CredentialError::ClockRollback),
            CredentialLifetimeState::Expired => Err(CredentialError::Expired),
            CredentialLifetimeState::Fresh | CredentialLifetimeState::RefreshRequired => Ok(()),
        }
    }
}

fn elapsed(lifetime: CredentialLifetime, now: CredentialTimestamp) -> Result<u32, CredentialError> {
    let seconds = now
        .as_seconds()
        .checked_sub(lifetime.observed_at().as_seconds())
        .ok_or(CredentialError::ClockRollback)?;
    // A very late observation still latches the exclusive expiry.
    Ok(u32::try_from(seconds)
        .unwrap_or(u32::MAX)
        .min(lifetime.expires_in()))
}
