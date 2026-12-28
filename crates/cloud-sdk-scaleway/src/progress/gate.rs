use cloud_sdk::rate_limit::{
    DelayConflictPolicy, DelaySeconds, ExcessDelayPolicy, PastTimestampPolicy, QuotaBuckets,
    QuotaDelayPolicy, WallClockTimestamp, decide_delay,
};
use cloud_sdk::retry::{MaxAttempts, MonotonicDuration, MonotonicInstant, RetryPolicy};
use cloud_sdk::transport::ResponseHeaders;

use super::{ProgressError, RateHeaders, RateMetadata, RateScope};

/// Caller-selected schedule bounds. All monotonic ticks are milliseconds.
/// The count includes observations with zero delay.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScheduleLimits {
    observations: u32,
    single: MonotonicDuration,
    cumulative: MonotonicDuration,
    elapsed: MonotonicDuration,
}

impl ScheduleLimits {
    /// Requires a positive observation count and elapsed budget. Setting
    /// either delay allowance to zero disallows positive waits.
    pub const fn new(
        observations: u32,
        single: MonotonicDuration,
        cumulative: MonotonicDuration,
        elapsed: MonotonicDuration,
    ) -> Result<Self, ProgressError> {
        if observations == 0 || elapsed.get() == 0 {
            return Err(ProgressError::ScheduleBudget);
        }
        Ok(Self {
            observations,
            single,
            cumulative,
            elapsed,
        })
    }
}

/// Earliest local scheduling opportunity. Neither variant is a replay permit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[must_use]
pub enum GateDecision {
    /// No outstanding provider cooldown. Check operation policy independently.
    Ready,
    /// The caller can wait outside the SDK and then check the gate again.
    Wait {
        /// Earliest monotonic millisecond timestamp for further work.
        until: MonotonicInstant,
        /// Remaining delay in milliseconds at this observation.
        delay: MonotonicDuration,
    },
}

/// Single-owner, account- and service-specific cooldown schedule.
///
/// Feed metadata on success as well as throttling responses. An exhausted
/// bucket and `Retry-After` combine by taking the longest wait. Unknown or
/// absent metadata cannot clear an earlier cooldown. No operation is retried.
#[derive(Debug)]
pub struct RateGate<'a> {
    scope: RateScope<'a>,
    limits: ScheduleLimits,
    started: MonotonicInstant,
    last: MonotonicInstant,
    wall: Option<WallClockTimestamp>,
    not_before: MonotonicInstant,
    observations: u32,
    charged: MonotonicDuration,
    stopped: Option<ProgressError>,
}

impl<'a> RateGate<'a> {
    /// Starts a fresh local gate. The caller chooses its lifetime and partition.
    #[must_use]
    pub const fn new(
        scope: RateScope<'a>,
        limits: ScheduleLimits,
        started: MonotonicInstant,
    ) -> Self {
        Self {
            scope,
            limits,
            started,
            last: started,
            wall: None,
            not_before: started,
            observations: 0,
            charged: MonotonicDuration::new(0),
            stopped: None,
        }
    }

    /// Neutral policy allowing the initial attempt only. Opting into replay
    /// requires the caller's separate fingerprint-bound retry controller.
    #[must_use]
    pub fn no_retries() -> RetryPolicy {
        let once = MaxAttempts::new(1).unwrap_or_else(|_| unreachable!("one is nonzero"));
        RetryPolicy::new(once, MonotonicDuration::new(0), MonotonicDuration::new(0))
    }

    /// Returns accepted metadata observations, not the number of HTTP attempts.
    #[must_use]
    pub const fn observations(&self) -> u32 {
        self.observations
    }

    /// Returns cumulative cooldown extensions, excluding overlapping time.
    #[must_use]
    pub const fn charged(&self) -> MonotonicDuration {
        self.charged
    }

    /// Permanently closes this gate, including any outstanding wait.
    pub fn cancel(&mut self) {
        self.stopped = Some(ProgressError::Cancelled);
    }

    /// Rechecks the partition, clock, deadline and cancellation after waiting.
    /// A foreign scope cannot inspect or modify this schedule.
    pub fn check(
        &mut self,
        scope: RateScope<'_>,
        now: MonotonicInstant,
    ) -> Result<GateDecision, ProgressError> {
        if scope != self.scope {
            return Err(ProgressError::ScopeMismatch);
        }
        if let Some(error) = self.stopped {
            return Err(error);
        }
        if now < self.last {
            self.stopped = Some(ProgressError::InvalidClock);
            return Err(ProgressError::InvalidClock);
        }
        if now.get().saturating_sub(self.started.get()) >= self.limits.elapsed.get() {
            self.stopped = Some(ProgressError::ScheduleBudget);
            return Err(ProgressError::ScheduleBudget);
        }
        self.last = now;
        Ok(self.decision(now))
    }

    /// Consumes one response observation. Sample both clocks at receipt.
    /// A time or budget error closes this gate without charging a partial wait.
    pub fn observe(
        &mut self,
        metadata: RateMetadata<'_>,
        now: MonotonicInstant,
    ) -> Result<GateDecision, ProgressError> {
        let _ = self.check(metadata.scope, now)?;
        self.try_record(Ok(metadata), now)
    }

    /// Processes retained response fields in one step. A malformed field
    /// stops the matching gate, but never changes a foreign partition.
    pub fn observe_headers(
        &mut self,
        scope: RateScope<'_>,
        profile: RateHeaders,
        headers: &ResponseHeaders<'_>,
        wall: WallClockTimestamp,
        now: MonotonicInstant,
    ) -> Result<GateDecision, ProgressError> {
        let _ = self.check(scope, now)?;
        self.try_record(
            RateMetadata::from_headers(scope, profile, headers, wall),
            now,
        )
    }

    fn try_record(
        &mut self,
        metadata: Result<RateMetadata<'_>, ProgressError>,
        now: MonotonicInstant,
    ) -> Result<GateDecision, ProgressError> {
        let result = metadata.and_then(|metadata| self.record(metadata, now));
        if let Err(error) = result {
            self.stopped = Some(error);
        }
        result
    }

    fn record(
        &mut self,
        metadata: RateMetadata<'_>,
        now: MonotonicInstant,
    ) -> Result<GateDecision, ProgressError> {
        let count = self
            .observations
            .checked_add(1)
            .filter(|value| *value <= self.limits.observations)
            .ok_or(ProgressError::ScheduleBudget)?;
        // The neutral HTTP-date policy is second-based. Keep the provider's
        // subsecond quota evidence exact until after conversion to milliseconds.
        let policy = QuotaDelayPolicy::new(
            DelaySeconds::new(self.limits.single.get().div_ceil(1000)),
            PastTimestampPolicy::Reject,
            ExcessDelayPolicy::Reject,
            DelayConflictPolicy::Longest,
        );
        let standard = decide_delay(
            &QuotaBuckets::new(),
            metadata.retry_after(),
            metadata.wall,
            self.wall,
            policy,
        )
        .map_err(ProgressError::Delay)?;
        let retry = standard
            .map_or(0, |value| value.delay().get())
            .checked_mul(1000)
            .ok_or(ProgressError::InvalidClock)?;
        let wait = retry.max(metadata.exhausted_delay().unwrap_or_default());
        if wait > self.limits.single.get() {
            return Err(ProgressError::ScheduleBudget);
        }
        let proposed = now
            .get()
            .checked_add(wait)
            .ok_or(ProgressError::InvalidClock)?;
        let deadline = self.not_before.get().max(proposed);
        if deadline.saturating_sub(self.started.get()) >= self.limits.elapsed.get() {
            return Err(ProgressError::ScheduleBudget);
        }
        let extension = deadline.saturating_sub(self.not_before.get().max(now.get()));
        let charged = self
            .charged
            .get()
            .checked_add(extension)
            .filter(|value| *value <= self.limits.cumulative.get())
            .ok_or(ProgressError::ScheduleBudget)?;
        self.observations = count;
        self.charged = MonotonicDuration::new(charged);
        self.not_before = MonotonicInstant::new(deadline);
        self.wall = Some(metadata.wall);
        Ok(self.decision(now))
    }

    fn decision(&self, now: MonotonicInstant) -> GateDecision {
        if now >= self.not_before {
            GateDecision::Ready
        } else {
            GateDecision::Wait {
                until: self.not_before,
                delay: MonotonicDuration::new(self.not_before.get().saturating_sub(now.get())),
            }
        }
    }
}
