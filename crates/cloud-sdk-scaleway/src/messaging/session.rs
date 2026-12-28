use super::{Action, Error, Operation, Permissions, Prepared, Scope};
use crate::{
    credentials::{AccessKeyPair, CredentialSnapshot, Credentials},
    wire::aws_query::Service,
    workflow::{Delivery, Resolution},
};
use cloud_sdk::{
    authentication::{CredentialAttemptGeneration, CredentialTimestamp, MAX_SCOPE_VALUE_BYTES},
    transport::DeliveryPhase,
};

/// How the last locally admitted submission ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Completion {
    /// Fully checked service response. Inspect individual batch outcomes.
    Checked,
    /// Failed; consult the error and delivery phase.
    Failed,
    /// Cooperatively stopped or a future dropped before classification.
    Cancelled,
    /// Caller explicitly confirmed external reconciliation.
    Reconciled,
}

/// A non-secret delivery record retained across future cancellation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Submission {
    /// Exact action selected by the prepared operation.
    pub action: Action,
    /// Session-local, strictly increasing confirmation number.
    pub nonce: u64,
    /// Furthest known delivery; unknown send state is always PossiblySent.
    pub phase: DeliveryPhase,
    /// C13 transport outcome. A checked HTTP reply may still fail typed XML checks.
    pub delivery: Delivery,
    /// Final status, including a status observed before a transport failure.
    pub status: Option<u16>,
    /// Local completion classification.
    pub completion: Completion,
}

impl Submission {
    /// Whether another submission on this session needs prior reconciliation.
    #[must_use]
    pub const fn needs_reconciliation(self) -> bool {
        matches!(self.completion, Completion::Failed | Completion::Cancelled)
            // Even inspection can incur a charge. State reconciliation is
            // independently classified by Action::requires_reconciliation.
            && !matches!(self.phase, DeliveryPhase::NotSent)
    }
}

/// One serial submission stream for a protected C7 product credential snapshot.
/// Nonces are local consent evidence, not service deduplication identifiers.
/// Persist the high-water mark and outstanding uncertainty outside this object
/// before replacing a session or process. This type does not refresh credentials.
pub struct Session<'a> {
    pub(super) scope: Scope,
    pub(super) credential: CredentialSnapshot<'a, AccessKeyPair>,
    pub(super) expires: Option<CredentialTimestamp>,
    pub(super) service: Service,
    pub(super) transport_timeout: Option<u16>,
    permissions: Permissions,
    highest: u64,
    pub(super) last: Option<Submission>,
}

impl<'a> Session<'a> {
    /// Bind independent account, service and permissions to an already admitted
    /// access-key pair. Supply zero for the first new nonce stream, or the
    /// last spent nonce from durable caller state when resuming.
    pub fn new(
        scope: Scope,
        service: Service,
        permissions: Permissions,
        owner: &Credentials<'a, AccessKeyPair>,
        now: CredentialTimestamp,
        highest: u64,
    ) -> Result<Self, Error> {
        let destination = scope.destination(service)?;
        let mut audience = [0; MAX_SCOPE_VALUE_BYTES];
        let binding = destination
            .authentication(&mut audience)
            .map_err(|_| Error::Scope)?;
        let expected = binding.credential_scope().map_err(Error::Credential)?;
        let credential = owner.snapshot(expected, now).map_err(Error::Credential)?;
        Ok(Self {
            scope,
            credential,
            expires: owner.lifetime().map(|t| t.expires_at()),
            service,
            permissions,
            highest,
            last: None,
            transport_timeout: None,
        })
    }

    /// The exact credential generation captured at admission.
    #[must_use]
    pub fn generation(&self) -> CredentialAttemptGeneration {
        self.credential.generation()
    }

    /// Last spent nonce, including failed and cancelled preparations.
    #[must_use]
    pub const fn high_water_mark(&self) -> u64 {
        self.highest
    }

    /// Last accepted local submission; a refused replay does not overwrite it.
    #[must_use]
    pub const fn last_submission(&self) -> Option<Submission> {
        self.last
    }

    /// Record external reconciliation of one uncertain state transition.
    /// This does not reopen credentials, reset nonces or authorize a retry.
    pub fn acknowledge_reconciliation(
        &mut self,
        action: Action,
        nonce: u64,
        resolution: Resolution,
    ) -> Result<(), Error> {
        let record = self.last.as_mut().ok_or(Error::Mismatch)?;
        if !record.needs_reconciliation() || record.action != action || record.nonce != nonce {
            return Err(Error::Mismatch);
        }
        record.completion = Completion::Reconciled;
        record.delivery = Delivery::Reconciled(resolution);
        Ok(())
    }

    pub(super) fn admit<T: Operation>(
        &mut self,
        query: &Prepared<'_, T>,
        nonce: u64,
    ) -> Result<(), Error> {
        if self.last.is_some_and(Submission::needs_reconciliation) {
            return Err(Error::PendingReconciliation);
        }
        if nonce <= self.highest {
            return Err(Error::Nonce);
        }
        self.highest = nonce;
        // A dropped future retains this conservative record without requiring
        // another poll. Advance the phase immediately before invoking transport.
        self.last = Some(Submission {
            action: T::ACTION,
            nonce,
            phase: DeliveryPhase::NotSent,
            delivery: Delivery::Unattempted,
            status: None,
            completion: Completion::Cancelled,
        });
        let check = query.check_credential(self.scope, self.service, self.permissions);
        if check.is_err() {
            self.complete(Completion::Failed);
        }
        check
    }

    pub(super) fn complete(&mut self, completion: Completion) {
        if let Some(record) = &mut self.last {
            record.completion = completion;
        }
    }
}
