use super::{Completion, Error, Grant, Observation, Prepared, Scratch, Source};
use crate::{
    credentials::{CredentialSnapshot, Credentials, ProductToken},
    workflow::{Approval, Delivery, Resolution},
};
use cloud_sdk::{
    authentication::CredentialTimestamp, operation::PermitValidity, transport::DeliveryPhase,
};

/// Single-use C13 authority inputs, independent of the selected request.
/// Every operation is treated conservatively as potentially billable.
#[must_use]
pub struct Budget {
    /// C13 requires [Approval::BillableMutation] for this potentially billable POST.
    pub approval: Approval,
    /// Approval times in UTC.
    pub validity: PermitValidity,
    /// Maximum allowed delay before handoff, up to 300 seconds.
    pub max_delay_seconds: u16,
    /// Total admitted runtime, 1..=300 seconds.
    pub timeout_seconds: u16,
}

/// Last local admission; no query text, target or token is retained.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Submission {
    /// Session-local approval number.
    pub nonce: u64,
    /// C13 HTTP outcome, not proof of typed success.
    pub delivery: Delivery,
    /// Last possible delivery point.
    pub phase: DeliveryPhase,
    /// Known response status, when available.
    pub status: Option<u16>,
    /// Typed operation result.
    pub completion: Completion,
}

impl Submission {
    /// Includes charges for failed reads and uncertainty after malformed HTTP 200.
    #[must_use]
    pub const fn needs_reconciliation(self) -> bool {
        matches!(self.completion, Completion::Failed | Completion::Cancelled)
            && !matches!(self.phase, DeliveryPhase::NotSent)
    }
}

/// One serialized nonce stream on one source and token generation.
/// Never follows rotation. Persist the high-water mark and outstanding
/// reconciliation state before replacing a process or session.
pub struct Session<'a> {
    pub(super) source: Source<'a>,
    pub(super) credential: CredentialSnapshot<'a, ProductToken>,
    pub(super) expires: Option<CredentialTimestamp>,
    highest: u64,
    pub(super) last: Option<Submission>,
    pub(super) native_timeout: Option<u16>,
}

impl<'a> Session<'a> {
    /// Bind an independently issued Cockpit token and its observed grants.
    /// The caller attests these permissions, not successful remote enforcement.
    pub fn new(
        source: Source<'a>,
        grants: &'a [Grant],
        owner: &Credentials<'a, ProductToken>,
        now: CredentialTimestamp,
        highest: u64,
    ) -> Result<Self, Error> {
        if source.kind() != crate::endpoint::CockpitKind::Metrics {
            return Err(Error::Scope);
        }
        if grants.len() > 6 || !grants.contains(&Grant::ReadMetrics) {
            return Err(Error::Permission);
        }
        let base = super::super::Session::new(source, grants, owner, now, highest)?;
        Ok(Self {
            source,
            credential: base.credential,
            expires: base.expires,
            highest,
            last: None,
            native_timeout: None,
        })
    }

    /// Highest spent nonce, including failed or cancelled submissions.
    #[must_use]
    pub const fn high_water_mark(&self) -> u64 {
        self.highest
    }

    /// Last local admission, retained even on dropped futures.
    #[must_use]
    pub const fn last_submission(&self) -> Option<Submission> {
        self.last
    }

    /// Record external evidence. Never reauthorizes or replays the operation.
    pub fn reconcile(&mut self, nonce: u64, resolution: Resolution) -> Result<(), Error> {
        let record = self.last.as_mut().ok_or(Error::Intent)?;
        if !record.needs_reconciliation() || record.nonce != nonce {
            return Err(Error::Intent);
        }
        record.completion = Completion::Reconciled;
        record.delivery = Delivery::Reconciled(resolution);
        Ok(())
    }

    pub(super) fn admit(
        &mut self,
        p: &Prepared<'_>,
        nonce: u64,
        budget: &Budget,
        scratch: &mut Scratch<'_>,
    ) -> Result<(), Error> {
        scratch.clear();
        if self.last.is_some_and(Submission::needs_reconciliation) {
            return Err(Error::Pending);
        }
        if nonce <= self.highest {
            return Err(Error::Intent);
        }
        self.highest = nonce;
        self.last = Some(Submission {
            nonce,
            delivery: Delivery::Unattempted,
            phase: DeliveryPhase::NotSent,
            status: None,
            completion: Completion::Failed,
        });
        if p.source != self.source {
            return Err(Error::Scope);
        }
        if self
            .native_timeout
            .is_some_and(|t| t != budget.timeout_seconds)
        {
            return Err(Error::Deadline);
        }
        if scratch.body.len() < p.bounds.response_bytes || scratch.headers.len() < 140 {
            return Err(Error::Limit);
        }
        self.complete(Completion::Cancelled);
        Ok(())
    }

    pub(super) fn complete(&mut self, completion: Completion) {
        if let Some(record) = &mut self.last {
            record.completion = completion;
        }
    }
}

pub(super) struct Window {
    last: Observation,
    latest: u64,
    deadline_utc: u64,
    deadline_mono: u64,
}

impl Window {
    pub(super) fn new(
        budget: &Budget,
        first: Observation,
        expires: Option<CredentialTimestamp>,
    ) -> Result<Self, Error> {
        let issued = budget.validity.issued_at().as_seconds();
        let timeout = u64::from(budget.timeout_seconds);
        let deadline_mono = first
            .monotonic
            .as_seconds()
            .checked_add(timeout)
            .ok_or(Error::Deadline)?;
        let deadline_utc = first
            .utc
            .as_seconds()
            .checked_add(timeout)
            .ok_or(Error::Deadline)?;
        if first.cancelled {
            return Err(Error::Cancelled);
        }
        if !(1..=300).contains(&timeout)
            || budget.max_delay_seconds > 300
            || first.utc.as_seconds() < issued
            || deadline_utc > budget.validity.expires_at().as_seconds()
            || expires.is_some_and(|t| deadline_mono > t.as_seconds())
        {
            return Err(Error::Deadline);
        }
        let mut result = Self {
            last: first,
            latest: issued.saturating_add(u64::from(budget.max_delay_seconds)),
            deadline_mono,
            deadline_utc,
        };
        result.check(first, true)?;
        Ok(result)
    }

    pub(super) fn check(&mut self, now: Observation, before_send: bool) -> Result<(), Error> {
        if now.cancelled {
            return Err(Error::Cancelled);
        }
        if now.utc < self.last.utc
            || now.monotonic < self.last.monotonic
            || now.monotonic.as_seconds() >= self.deadline_mono
            || now.utc.as_seconds() >= self.deadline_utc
            || before_send && now.utc.as_seconds() > self.latest
        {
            return Err(Error::Deadline);
        }
        self.last = now;
        Ok(())
    }
}
