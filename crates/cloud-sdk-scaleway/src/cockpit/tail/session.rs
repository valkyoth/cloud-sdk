use super::{Error, Grant, LogSource, Prepared};
use crate::{
    credentials::{
        CredentialError, CredentialScope, CredentialSnapshot, Credentials, ProductToken,
    },
    workflow::{Approval, Resolution},
};
use cloud_sdk::{
    authentication::{CredentialTimestamp, MAX_SCOPE_VALUE_BYTES},
    operation::{PermitValidity, PlanCost},
    transport::DeliveryPhase,
};

/// Independent approval for one tail, not an HTTP catalog action.
#[must_use]
pub struct Budget {
    /// Must be [Approval::BillableRead] with an admitted price and ceiling.
    pub approval: Approval,
    /// Independently observed UTC issuance and exclusive expiry.
    pub validity: PermitValidity,
    /// Latest permitted handoff relative to issuance, 0..=300 seconds.
    pub max_delay_seconds: u16,
    /// Total admitted runtime, including upgrade and callbacks, 1..=60 seconds.
    pub timeout_seconds: u16,
}

/// Decision on an entire checked message, including any dropped entries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Flow {
    /// Accepted all entries; read another event within the remaining budgets.
    Continue,
    /// Accepted all entries; terminate now.
    Stop,
    /// Could not accept this entire event. No retry; partial effects are possible.
    Reject,
}

/// Explicit successful stop. Neither case guarantees complete history.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stop {
    /// The visitor accepted the last event and requested termination.
    Consumer,
    /// The connector verified a normal peer close.
    Closed,
    /// A finite local budget was reached exactly, after the last accepted event.
    Limit,
}

/// Conservative progress: only complete reads and whole accepted events count.
/// Never a resume cursor. Duplicate timestamps and out-of-order rows are possible.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Progress {
    /// Accounted inbound WebSocket frames, including control traffic.
    pub frames: usize,
    /// Accounted inbound WebSocket bytes.
    pub wire_bytes: usize,
    /// Complete text messages received, including malformed ones.
    pub received: usize,
    /// Complete messages checked before the callback.
    pub checked: usize,
    /// Explicit upstream drops on checked events, including refused events.
    pub reported_drops: usize,
    /// Whole events acknowledged by the visitor.
    pub accepted: usize,
    /// Log lines in acknowledged events, never including dropped entries.
    pub lines: usize,
}

/// One spent authorization. No sensitive target, raw data or credential retained.
#[must_use]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Report {
    /// Spent nonce, including before the first poll.
    pub nonce: u64,
    /// Immutable Cockpit product token generation.
    pub generation: u32,
    /// Last possible upgrade delivery point.
    pub phase: DeliveryPhase,
    /// Actual observed HTTP status when known.
    pub status: Option<u16>,
    /// Accounted reads and acknowledgements, including on failure.
    pub progress: Progress,
    /// Why the operation stopped. Dropping an unfinished permit records cancellation.
    pub outcome: Result<Stop, Error>,
    /// External reconciliation, never permission to replay.
    pub resolution: Option<Resolution>,
}

impl Report {
    /// Charges and partial observations can survive a failed or cancelled session.
    #[must_use]
    pub const fn needs_reconciliation(self) -> bool {
        self.outcome.is_err()
            && self.resolution.is_none()
            && !matches!(self.phase, DeliveryPhase::NotSent)
    }
}

impl LogSource<'_> {
    pub(super) fn with_scope<T>(
        self,
        check: impl FnOnce(CredentialScope<'_>) -> Result<T, CredentialError>,
    ) -> Result<T, Error> {
        let mut host = [0; 253];
        let dest = self.0.destination(&mut host).map_err(|_| Error::Scope)?;
        let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
        let scope = dest
            .authentication(&mut audience)
            .map_err(|_| Error::Scope)?
            .credential_scope()
            .map_err(Error::Credential)?;
        check(scope).map_err(Error::Credential)
    }
}

/// One serialized nonce stream for log tail only. Does not follow rotation.
pub struct Session<'a> {
    source: LogSource<'a>,
    credential: CredentialSnapshot<'a, ProductToken>,
    expires: Option<CredentialTimestamp>,
    highest: u64,
    last: Option<Report>,
}

impl<'a> Session<'a> {
    /// Bind an independent token grant to the selected source's C7 identity.
    /// The caller attests the grant; the server remains authoritative.
    pub fn new(
        source: LogSource<'a>,
        grant: Grant,
        owner: &Credentials<'a, ProductToken>,
        now: CredentialTimestamp,
        highest: u64,
    ) -> Result<Self, Error> {
        if grant != Grant::ReadLogs {
            return Err(Error::Permission);
        }
        Ok(Self {
            source,
            credential: source.with_scope(|scope| owner.snapshot(scope, now))?,
            expires: owner.lifetime().map(|t| t.expires_at()),
            highest,
            last: None,
        })
    }

    /// Highest spent nonce. Persist across session replacement.
    #[must_use]
    pub const fn high_water_mark(&self) -> u64 {
        self.highest
    }

    /// Read the retained outcome even after cancellation, failure or visitor rejection.
    #[must_use]
    pub const fn last_submission(&self) -> Option<Report> {
        self.last
    }

    /// Record independent evidence for an uncertain submission. No retry or rearming.
    pub fn reconcile(&mut self, nonce: u64, resolution: Resolution) -> Result<(), Error> {
        let report = self.last.as_mut().ok_or(Error::Intent)?;
        if report.nonce != nonce || !report.needs_reconciliation() {
            return Err(Error::Intent);
        }
        report.resolution = Some(resolution);
        Ok(())
    }

    /// Consume an exact immutable prepared request and explicit charge approval.
    /// No replacement target, grant, limits or token can be supplied at dispatch.
    pub fn authorize<'p>(
        &'p mut self,
        prepared: Prepared<'p>,
        nonce: u64,
        budget: Budget,
    ) -> Result<Permit<'p, 'a>, Error> {
        if self.last.is_some_and(Report::needs_reconciliation) {
            return Err(Error::Pending);
        }
        if nonce <= self.highest {
            return Err(Error::Intent);
        }
        if self.source != prepared.source {
            return Err(Error::Scope);
        }
        let Approval::BillableRead(cost) = budget.approval else {
            return Err(Error::Intent);
        };
        if !(1..=60).contains(&budget.timeout_seconds) || budget.max_delay_seconds > 300 {
            return Err(Error::Deadline);
        }
        self.highest = nonce;
        let record = self.last.insert(Report {
            nonce,
            generation: self.credential.generation().get(),
            phase: DeliveryPhase::NotSent,
            status: None,
            progress: Progress::default(),
            outcome: Err(Error::Cancelled),
            resolution: None,
        });
        Ok(Permit {
            prepared,
            record,
            credential: &self.credential,
            expires: self.expires,
            cost,
            timeout: budget.timeout_seconds,
            max_delay: budget.max_delay_seconds,
            validity: budget.validity,
        })
    }
}

/// Single-use, exact WSS authorization. A failed, abandoned or dropped attempt
/// cannot be dispatched again. Its nonce was already spent by [Session::authorize].
///
/// ```compile_fail,E0382
/// use cloud_sdk_scaleway::cockpit::{Observation, tail::*};
/// fn replay(permit: Permit<'_, '_>, connector: &impl BlockingConnector,
///           clock: fn() -> Observation, scratch: &mut [u8]) {
///     let _ = permit.execute_blocking(connector, clock, scratch, |_| Flow::Stop);
///     let _ = permit.execute_blocking(connector, clock, scratch, |_| Flow::Stop);
/// }
/// ```
#[must_use]
pub struct Permit<'p, 'a> {
    pub(super) prepared: Prepared<'p>,
    pub(super) credential: &'p CredentialSnapshot<'a, ProductToken>,
    pub(super) expires: Option<CredentialTimestamp>,
    pub(super) record: &'p mut Report,
    pub(super) validity: PermitValidity,
    pub(super) timeout: u16,
    pub(super) max_delay: u16,
    cost: PlanCost,
}

impl Permit<'_, '_> {
    /// Exact price and spending ceiling acknowledged for this operation.
    #[must_use]
    pub const fn cost(&self) -> PlanCost {
        self.cost
    }
}
