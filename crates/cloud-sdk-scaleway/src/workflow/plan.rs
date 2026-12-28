use cloud_sdk::authentication::{AuthenticationScopePolicy, ScopeValue};
use cloud_sdk::operation::{
    AttemptBudget, BodyReplayability, CanonicalPlanFingerprint, ExecutionPermitError,
    PermitContext, PermitIdempotencyKey, PermitTimestamp, PermitValidity, PlanChange,
    PlanConfirmation, PlanCost, PlanFingerprintBuildError, PlanFingerprintDigest,
    PlanFingerprintScope, PlanSubject, ProviderService, ReplayPolicy, ResponsePolicy,
    build_canonical_plan, build_plan_digest,
};
use cloud_sdk::retry::FingerprintHasher;
use cloud_sdk::transport::RawResponsePolicy;
use core::convert::Infallible;

use super::{BoundOperation, OperationPolicy, Permit, Risk, WorkflowError, WorkflowScope};

/// Caller acknowledgement of the exact impact and, where applicable, the
/// observed price and spending ceiling. This value is consumed by review.
pub enum Approval {
    /// Authorize an effective, non-destructive mutation.
    Mutation,
    /// Explicitly acknowledge destructive effects.
    Destructive,
    /// Authorize the charge for a read.
    BillableRead(PlanCost),
    /// Authorize a state change and charge.
    BillableMutation(PlanCost),
    /// Authorize destructive effects and the associated charge.
    BillableDestructive(PlanCost),
}

impl Approval {
    fn check(self, risk: Risk) -> Result<Option<PlanCost>, WorkflowError> {
        match (self, risk) {
            (Self::Mutation, Risk::Mutation) | (Self::Destructive, Risk::Destructive) => Ok(None),
            (Self::BillableRead(cost), Risk::BillableRead)
            | (Self::BillableMutation(cost), Risk::BillableMutation)
            | (Self::BillableDestructive(cost), Risk::BillableDestructive) => Ok(Some(cost)),
            _ => Err(WorkflowError::WrongApproval),
        }
    }
}

/// Caller assessment based on actual remote state, independent of validation
/// of request syntax. It is not proof of a server-side compare-and-set.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RemoteState {
    /// No state read is asserted. Only allowed where the operation permits it.
    Unchecked,
    /// The caller observed the required remote preconditions.
    Satisfied,
    /// A remote precondition is stale, contradictory or unsatisfied.
    Unsatisfied,
    /// The reviewed action would make no effective change.
    NoChange,
}

/// Explicit per-plan repetition authority. The budget includes the first send.
pub enum Replay<'a> {
    /// Only recover a provably undelivered attempt.
    NotSent(AttemptBudget),
    /// Additionally allow generation-bound reconciliation after proof of
    /// non-application. This key is local, not an injected HTTP header.
    Reconciled(AttemptBudget, PermitIdempotencyKey<'a>),
}

/// One caller's non-reusable review inputs. The context must identify the
/// exact decision, including operation-specific preconditions and freshness.
#[must_use]
pub struct Confirmation<'a> {
    scope: WorkflowScope<'a>,
    context: PermitContext<'a>,
    validity: PermitValidity,
    approval: Approval,
    remote: RemoteState,
    replay: Option<Replay<'a>>,
}

impl<'a> Confirmation<'a> {
    /// Selects one attempt. Repetition requires a separate explicit opt-in.
    pub const fn new(
        scope: WorkflowScope<'a>,
        context: PermitContext<'a>,
        validity: PermitValidity,
        approval: Approval,
        remote: RemoteState,
    ) -> Self {
        Self {
            scope,
            context,
            validity,
            approval,
            remote,
            replay: None,
        }
    }

    /// Requests bounded repetition, subject to the source policy.
    pub const fn with_replay(mut self, replay: Replay<'a>) -> Self {
        self.replay = Some(replay);
        self
    }
}

impl<'r> BoundOperation<'r> {
    /// Consumes the bound request and caller confirmation. No alternative
    /// request is accepted when this plan is fingerprinted or dispatched.
    pub fn confirm<'a>(self, intent: Confirmation<'a>) -> Result<Review<'a>, WorkflowError>
    where
        'r: 'a,
    {
        let risk = self.policy.risk();
        if risk == Risk::Read {
            return Err(WorkflowError::UnnecessaryConfirmation);
        }
        let cost = intent.approval.check(risk)?;
        intent.scope.validate(&self.prepared)?;
        match intent.remote {
            RemoteState::NoChange => return Err(WorkflowError::NoChange),
            RemoteState::Unsatisfied => return Err(WorkflowError::Precondition),
            RemoteState::Unchecked if self.policy.observation_required => {
                return Err(WorkflowError::Precondition);
            }
            _ => {}
        }
        let (replay, attempts, idempotency) = match intent.replay {
            None => (
                ReplayPolicy::SingleAttempt,
                AttemptBudget::new(1).map_err(|_| WorkflowError::ReplayForbidden)?,
                None,
            ),
            Some(Replay::NotSent(budget)) if self.policy.replay != ReplayPolicy::SingleAttempt => {
                (ReplayPolicy::RecoverNotSent, budget, None)
            }
            Some(Replay::Reconciled(budget, key))
                if self.policy.replay == ReplayPolicy::ReconcileThenRetry =>
            {
                (ReplayPolicy::ReconcileThenRetry, budget, Some(key))
            }
            Some(_) => return Err(WorkflowError::ReplayForbidden),
        };
        if replay != ReplayPolicy::SingleAttempt
            && (attempts.get() < 2
                || self.prepared.body_replayability() != BodyReplayability::Replayable)
        {
            return Err(WorkflowError::ReplayForbidden);
        }
        let plan = PlanConfirmation::new(
            self.prepared,
            intent.scope.endpoint,
            identity(intent.scope.account),
            identity(intent.scope.tenant),
            intent.context,
            intent.validity,
            replay,
            attempts,
            // Billable reads change the reviewed spending commitment.
            PlanChange::ChangesState,
            cost,
            idempotency,
        );
        let binding = Binding {
            policy: self.policy,
            remote: intent.remote,
            service: self.prepared.service(),
            authentication: self.prepared.authentication_policy(),
            response: self.prepared.response_policy(),
            raw: self.prepared.raw_response_policy(),
            replayability: self.prepared.body_replayability(),
        };
        Ok(Review { plan, binding })
    }
}

fn identity(value: Option<ScopeValue<'_>>) -> PlanFingerprintScope<'_> {
    value.map_or(PlanFingerprintScope::Absent, |value| {
        PlanFingerprintScope::Value(value.as_str().as_bytes())
    })
}

// The core fingerprint identifies wire bytes and confirmation inputs. Keep
// non-wire policies separately for comparison against a newly prepared plan.
#[derive(Eq, PartialEq)]
pub(super) struct Binding<'a> {
    pub policy: OperationPolicy,
    remote: RemoteState,
    service: ProviderService<'a>,
    authentication: AuthenticationScopePolicy<'a>,
    response: ResponsePolicy,
    raw: RawResponsePolicy<'a>,
    replayability: BodyReplayability,
}

/// Validated caller intent awaiting an exact or strong-digest fingerprint.
/// The generic paths reject requests marked for additional provider evidence.
#[must_use]
pub struct Review<'a> {
    plan: PlanConfirmation<'a, 'a>,
    binding: Binding<'a>,
}

impl<'a> Review<'a> {
    /// Builds a bounded canonical plan. Sensitive bodies require [Self::digest].
    pub fn exact<'s>(
        self,
        output: &'s mut [u8],
    ) -> Result<ConfirmedPlan<'s>, PlanFingerprintBuildError<Infallible>>
    where
        'a: 's,
    {
        Ok(ConfirmedPlan {
            binding: self.binding,
            fingerprint: Fingerprint::Exact(build_canonical_plan(self.plan, output)?),
            minted: false,
        })
    }

    /// Uses an admitted caller-supplied collision-resistant hasher. The core
    /// clears canonical scratch immediately and owns the digest until drop.
    pub fn digest<'s, H: FingerprintHasher>(
        self,
        scratch: &mut [u8],
        output: &'s mut [u8],
        hasher: &H,
    ) -> Result<ConfirmedPlan<'s>, PlanFingerprintBuildError<H::Error>>
    where
        'a: 's,
    {
        Ok(ConfirmedPlan {
            binding: self.binding,
            fingerprint: Fingerprint::Digest(build_plan_digest(
                self.plan, scratch, output, hasher,
            )?),
            minted: false,
        })
    }
}

enum Fingerprint<'a> {
    Exact(CanonicalPlanFingerprint<'a, 'a, 'a>),
    Digest(PlanFingerprintDigest<'a, 'a, 'a>),
}

/// Cleanup-owning confirmation of the original request. The core subject
/// never escapes. Even dropping the permit does not re-enable issuance.
///
/// ```compile_fail
/// use cloud_sdk_scaleway::workflow::ConfirmedPlan;
/// fn duplicate(plan: ConfirmedPlan<'_>) { let _second = plan.clone(); }
/// ```
#[must_use]
pub struct ConfirmedPlan<'a> {
    pub(super) binding: Binding<'a>,
    fingerprint: Fingerprint<'a>,
    minted: bool,
}

impl ConfirmedPlan<'_> {
    pub(super) fn subject(&self) -> PlanSubject<'_, '_> {
        match &self.fingerprint {
            Fingerprint::Exact(value) => value.subject(),
            Fingerprint::Digest(value) => value.subject(),
        }
    }

    /// Mints one authority. A failed clock check also consumes this decision.
    pub fn authorize(&mut self, now: PermitTimestamp) -> Result<Permit<'_>, ExecutionPermitError> {
        if self.minted {
            return Err(ExecutionPermitError::AuthorityAlreadyMinted);
        }
        self.minted = true;
        Permit::new(&self.binding, self.subject(), now)
    }
}
