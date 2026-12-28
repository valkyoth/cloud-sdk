use cloud_sdk::operation::{
    CostPermit, DestructivePermit, ExecutionPermitError, MutationPermit, PermitDisposition,
    PermitIdempotencyKey, PermitScope, PermitState, PermitTimestamp, PlanSubject,
};
use cloud_sdk::transport::DeliveryPhase;

use super::{Attempt, ConfirmedPlan, OperationPolicy, plan::Binding};

/// Last known dispatch outcome. A checked response is not proof of final
/// resource state, task success or application of each batch item.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Delivery {
    /// No attempt has been reserved.
    Unattempted,
    /// Failure or cancellation. Reserved and abandoned attempts are uncertain.
    Failed(DeliveryPhase),
    /// The HTTP response passed the operation's core response policy.
    Checked,
    /// A caller performed operation-specific reconciliation.
    Reconciled(Resolution),
}

/// A conclusive provider-state observation, not an HTTP heuristic.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Resolution {
    /// The intended action was applied.
    Applied,
    /// The action was proven not applied.
    NotApplied,
    /// Only some effects were applied. Never replay the entire request.
    Partial,
}

pub(super) struct Record {
    pub delivery: Delivery,
    pub disposition: Option<PermitDisposition>,
}

enum Authority<'a> {
    Mutation(MutationPermit<'a, 'a>),
    Destructive(DestructivePermit<'a, 'a>),
    Cost(CostPermit<'a, 'a>),
}

// Each neutral permit enforces the same transitions with a different scope.
macro_rules! delegate {
    ($owner:expr, $method:ident($($arg:expr),*)) => {
        match $owner {
            Authority::Mutation(value) => value.$method($($arg),*),
            Authority::Destructive(value) => value.$method($($arg),*),
            Authority::Cost(value) => value.$method($($arg),*),
        }
    };
}

/// The single owner of a plan's attempt budget and reconciliation state.
/// A dropped attempt consumes budget and requires reconciliation.
#[must_use]
pub struct Permit<'a> {
    binding: &'a Binding<'a>,
    subject: PlanSubject<'a, 'a>,
    authority: Option<Authority<'a>>,
    record: Record,
}

/// Exclusive access to the exact attempt under investigation. Only the
/// caller's operation-specific read can establish the remote outcome.
#[must_use]
pub struct Reconciliation<'p, 'a>(&'p mut Permit<'a>);

impl Reconciliation<'_, '_> {
    /// Concludes this workflow without any replay, including after a partial
    /// application. For an inconclusive observation, drop this handle instead.
    pub fn resolve(self, resolution: Resolution) {
        self.0.authority = None;
        self.0.record = Record {
            delivery: Delivery::Reconciled(resolution),
            disposition: None,
        };
    }

    /// Asserts that an operation-specific read proved non-application. Only
    /// the original generation, fingerprint, idempotency identity and remaining
    /// budget can rearm the permit. No transport call occurs here.
    pub fn rearm_not_applied(
        self,
        key: PermitIdempotencyKey<'_>,
        now: PermitTimestamp,
    ) -> Result<(), ExecutionPermitError> {
        let Some(PermitDisposition::PendingReconciliation(token)) = self.0.record.disposition
        else {
            return Err(ExecutionPermitError::ReplayForbidden);
        };
        let authority = self
            .0
            .authority
            .as_mut()
            .ok_or(ExecutionPermitError::Spent)?;
        delegate!(
            authority,
            reconcile_not_applied(token, self.0.subject, key, now)
        )?;
        self.0.record = Record {
            delivery: Delivery::Reconciled(Resolution::NotApplied),
            disposition: None,
        };
        Ok(())
    }
}

impl<'a> Permit<'a> {
    pub(super) fn new(
        binding: &'a Binding<'a>,
        subject: PlanSubject<'a, 'a>,
        now: PermitTimestamp,
    ) -> Result<Self, ExecutionPermitError> {
        let authority = match subject.scope() {
            PermitScope::Mutation => Authority::Mutation(MutationPermit::new(subject, now)?),
            PermitScope::Destructive => {
                Authority::Destructive(DestructivePermit::new(subject, now)?)
            }
            PermitScope::Cost => Authority::Cost(CostPermit::new(subject, now)?),
        };
        Ok(Self {
            binding,
            subject,
            authority: Some(authority),
            record: Record {
                delivery: Delivery::Unattempted,
                disposition: None,
            },
        })
    }

    /// Returns the original source descriptor, including combined risk.
    #[must_use]
    pub const fn policy(&self) -> OperationPolicy {
        self.binding.policy
    }

    /// Reports the current neutral lifecycle state.
    #[must_use]
    pub fn state(&self) -> PermitState {
        self.authority
            .as_ref()
            .map_or(PermitState::Spent, |inner| delegate!(inner, state()))
    }

    /// Reports the most recent attempt, including a dropped future.
    #[must_use]
    pub const fn delivery(&self) -> Delivery {
        self.record.delivery
    }

    /// Reserves one attempt of the original request, sampling time again
    /// inside the consuming transport method.
    pub fn begin(&mut self, now: PermitTimestamp) -> Result<Attempt<'_, 'a>, ExecutionPermitError> {
        self.reserve(self.subject, now)
    }

    /// Additionally compares a freshly reviewed plan, including non-wire
    /// authentication, response and replay policies. This never substitutes
    /// the candidate request or transfers its authority.
    pub fn begin_for(
        &mut self,
        current: &ConfirmedPlan<'_>,
        now: PermitTimestamp,
    ) -> Result<Attempt<'_, 'a>, ExecutionPermitError> {
        if &current.binding != self.binding {
            return Err(ExecutionPermitError::FingerprintMismatch);
        }
        self.reserve(current.subject(), now)
    }

    fn reserve(
        &mut self,
        candidate: PlanSubject<'_, '_>,
        now: PermitTimestamp,
    ) -> Result<Attempt<'_, 'a>, ExecutionPermitError> {
        let authority = self.authority.as_mut().ok_or(ExecutionPermitError::Spent)?;
        let inner = delegate!(authority, begin_for(candidate, now))?;
        // This is the outcome if the attempt or its future is abandoned.
        self.record = Record {
            delivery: Delivery::Failed(DeliveryPhase::PossiblySent),
            disposition: None,
        };
        Ok(Attempt {
            inner,
            record: &mut self.record,
        })
    }

    /// Rearms only after this permit's own proven NotSent result. No send
    /// occurs here. The exact same request must still be admitted at dispatch.
    pub fn recover_not_sent(&mut self, now: PermitTimestamp) -> Result<(), ExecutionPermitError> {
        let Some(PermitDisposition::Recoverable(token)) = self.record.disposition else {
            return Err(ExecutionPermitError::RecoveryRequired);
        };
        let authority = self.authority.as_mut().ok_or(ExecutionPermitError::Spent)?;
        delegate!(authority, recover_not_sent(token, now))?;
        self.record.disposition = None;
        Ok(())
    }

    /// Opens an exclusive reconciliation for this permit's unresolved outcome.
    /// Dropping the handle makes no assertion about state. A checked HTTP
    /// response can be reconciled, but cannot mint a replay opportunity.
    pub fn reconciliation(&mut self) -> Result<Reconciliation<'_, 'a>, ExecutionPermitError> {
        if !matches!(
            self.delivery(),
            Delivery::Failed(DeliveryPhase::PossiblySent | DeliveryPhase::ResponseStarted)
                | Delivery::Checked
        ) {
            return Err(ExecutionPermitError::ReconciliationRequired);
        }
        Ok(Reconciliation(self))
    }
}
