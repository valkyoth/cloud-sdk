//! One-attempt price reviews for Registry writes and Cockpit HTTP ingestion.
//!
//! The caller reviews the exact proposal, including its source, size and
//! potential partial effects. A review is not an IAM grant, a price quote
//! or an aggregate spending limit. There is no implicit zero-cost option.

use crate::{
    endpoint::Destination,
    workflow::{Approval, Confirmation, OperationPolicy, RemoteState, WorkflowScope},
};
use cloud_sdk::operation::{
    ExecutionPermitError, PermitClock, PermitContext, PermitValidity, PlanCost, PreparedRequest,
    RetryEligibility,
};

/// Caller review consumed by one immutable proposal, including on failure or cancellation.
///
/// Use a fresh, independently priced [PlanCost] for every step and a trusted
/// Unix-seconds [PermitClock] that does not move backwards. The clock is
/// sampled at dispatch, not at confirmation or async future construction.
///
/// ```compile_fail
/// use cloud_sdk_scaleway::cost::CostApproval;
/// fn reuse(review: CostApproval<'_>) {
///     let _first = review;
///     let _second = review;
/// }
/// ```
///
/// ```compile_fail
/// use cloud_sdk_scaleway::cost::CostApproval;
/// fn duplicate(review: CostApproval<'_>) { let _copy = review.clone(); }
/// ```
#[must_use]
pub struct CostApproval<'a> {
    cost: PlanCost,
    validity: PermitValidity,
    clock: &'a (dyn PermitClock + Sync),
}

impl<'a> CostApproval<'a> {
    /// Confirm the positive observed price, same-currency ceiling and time
    /// window for one attempt. Expiry is exclusive.
    pub const fn new(
        cost: PlanCost,
        validity: PermitValidity,
        clock: &'a (dyn PermitClock + Sync),
    ) -> Self {
        Self {
            cost,
            validity,
            clock,
        }
    }

    // The product owns the exact request and any stream source through dispatch.
    // No detached permit, replaceable request or replay path is exposed.
    pub(crate) fn spend(
        self,
        policy: OperationPolicy,
        destination: Destination<'_>,
        prepared: PreparedRequest<'_>,
    ) -> Result<(), ExecutionPermitError> {
        let mismatch = ExecutionPermitError::ScopeMismatch;
        if policy.metadata().retry_eligibility() != RetryEligibility::Never {
            return Err(mismatch);
        }
        // PlanCost is opaque: its only constructor enforces 0 < price <= ceiling.
        // C13 rechecks the approved risk against the final operation and scope.
        let decision = Confirmation::new(
            WorkflowScope::from_destination(destination).map_err(|_| mismatch)?,
            PermitContext::new(policy.operation().as_str().as_bytes()).map_err(|_| mismatch)?,
            self.validity,
            Approval::BillableMutation(self.cost),
            RemoteState::Unchecked,
        );
        let _review = policy
            .bind(prepared)
            .and_then(|bound| bound.confirm(decision))
            .map_err(|_| mismatch)?;
        let now = self.clock.now();
        if now < self.validity.issued_at() {
            return Err(ExecutionPermitError::NotYetValid);
        }
        if now >= self.validity.expires_at() {
            return Err(ExecutionPermitError::Expired);
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use cloud_sdk::operation::{CurrencyCode, PermitTimestamp, PlanCostError};
    use core::sync::atomic::{AtomicUsize, Ordering};

    fn valid<T, E: core::fmt::Debug>(result: Result<T, E>) -> T {
        result.unwrap_or_else(|e| unreachable!("invalid fixture: {e:?}"))
    }

    pub(crate) fn review(clock: &(dyn PermitClock + Sync)) -> CostApproval<'_> {
        let price = valid(PlanCost::new(valid(CurrencyCode::new("EUR")), 4, 25, 25));
        let interval = valid(PermitValidity::new(
            PermitTimestamp::from_seconds(10),
            PermitTimestamp::from_seconds(20),
        ));
        CostApproval::new(price, interval, clock)
    }

    pub(crate) fn approval() -> CostApproval<'static> {
        review(&|| PermitTimestamp::from_seconds(10))
    }

    #[derive(Default)]
    pub(crate) struct Clock {
        pub(crate) time: AtomicUsize,
        pub(crate) samples: AtomicUsize,
    }

    impl PermitClock for Clock {
        fn now(&self) -> PermitTimestamp {
            self.samples.fetch_add(1, Ordering::Relaxed);
            PermitTimestamp::from_seconds(valid(u64::try_from(self.time.load(Ordering::Relaxed))))
        }
    }

    #[test]
    fn only_a_positive_price_within_the_reviewed_ceiling_can_be_supplied() {
        let currency = valid(CurrencyCode::new("EUR"));
        assert_eq!(
            PlanCost::new(currency, 2, 0, 25),
            Err(PlanCostError::ZeroObservedPrice)
        );
        assert_eq!(
            PlanCost::new(currency, 2, 26, 25),
            Err(PlanCostError::SpendingCeilingExceeded)
        );
    }
}
