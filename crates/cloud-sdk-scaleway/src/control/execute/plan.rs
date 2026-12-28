use super::{
    Approval, Authority, Call, Dispatch, PermitContext, PermitTimestamp, PermitValidity, PlanError,
    RemoteState, Risk, fingerprint,
};
use crate::endpoint::Destination;
use crate::workflow::{Confirmation, ConfirmedPlan, ReadRequest, WorkflowScope};
use cloud_sdk::authentication::MAX_SCOPE_VALUE_BYTES;
use cloud_sdk::operation::OperationId;
use cloud_sdk::transport::{MediaType, RequestHeader};
use cloud_sdk_sanitization::sanitize_bytes;

/// One caller decision. The source-owned risk determines which variant is valid.
#[must_use]
pub enum Decision<'a> {
    /// Only an uncharged, direct inventory read with no remote precondition.
    Read,
    /// Acknowledge the exact impact and cost, with a bounded validity interval.
    Confirm {
        /// Explicit effect and, where required, price and spending ceiling.
        approval: Approval,
        /// Independent assessment of the requested change and prerequisites.
        remote: RemoteState,
        /// Caller-owned review identity, including operation-specific evidence.
        context: PermitContext<'a>,
        /// Inclusive issuance time and exclusive expiry.
        validity: PermitValidity,
    },
}

/// Stable backing for the audience, fixed request headers and digest.
/// Retain this until the plan and all its dispatch handles have been dropped.
pub struct PlanStorage {
    audience: [u8; MAX_SCOPE_VALUE_BYTES],
    headers: [RequestHeader<'static>; 2],
    digest: [u8; fingerprint::DIGEST_BYTES],
}

impl PlanStorage {
    /// Creates empty reusable storage; no secret or request body is copied here.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            audience: [0; MAX_SCOPE_VALUE_BYTES],
            headers: [RequestHeader::accept(MediaType::JSON); 2],
            digest: [0; fingerprint::DIGEST_BYTES],
        }
    }
}

impl Default for PlanStorage {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for PlanStorage {
    fn drop(&mut self) {
        sanitize_bytes(&mut self.digest);
        sanitize_bytes(&mut self.audience);
    }
}

/// Immutable wire plan with a single opportunity to authorize dispatch.
#[must_use]
pub struct Plan<'a> {
    destination: Destination<'a>,
    operation: OperationId,
    risk: Risk,
    authority: Authority<Option<ReadRequest<'a>>, ConfirmedPlan<'a>>,
}

impl<'a> Call<'a> {
    /// Bind the final operation and consume its decision. No replacement target,
    /// body, headers, client scope or risk can be supplied during execution.
    pub(in crate::control) fn plan(
        self,
        decision: Decision<'a>,
        storage: &'a mut PlanStorage,
    ) -> Result<Plan<'a>, PlanError> {
        let operation = self.bind(&mut storage.audience, &mut storage.headers)?;
        let authority = match decision {
            Decision::Read => Authority::Read(Some(operation.read()?)),
            Decision::Confirm {
                approval,
                remote,
                context,
                validity,
            } => {
                let scope = WorkflowScope::from_destination(self.destination)?;
                let intent = Confirmation::new(scope, context, validity, approval, remote);
                let review = operation.confirm(intent)?;
                Authority::Confirmed(fingerprint::confirm(
                    review,
                    self.target.as_str().len(),
                    self.body.map_or(0, <[u8]>::len),
                    &mut storage.digest,
                )?)
            }
        };
        Ok(Plan {
            destination: self.destination,
            operation: self.operation,
            risk: self.risk,
            authority,
        })
    }
}

impl Plan<'_> {
    /// Identifies the operation reviewed by the generated binding.
    #[must_use]
    pub const fn operation(&self) -> OperationId {
        self.operation
    }

    /// Returns the reviewed impact and cost classification.
    #[must_use]
    pub const fn risk(&self) -> Risk {
        self.risk
    }

    /// Mints one dispatch handle. Dropping it, cancellation, a clock failure,
    /// or a failed attempt never authorizes another dispatch from this plan.
    pub fn authorize(&mut self, now: PermitTimestamp) -> Result<Dispatch<'_>, PlanError> {
        match &mut self.authority {
            Authority::Read(request) => {
                let request = request
                    .take()
                    .ok_or(cloud_sdk::operation::ExecutionPermitError::AuthorityAlreadyMinted)?;
                Ok(Dispatch::read(self.destination, request))
            }
            Authority::Confirmed(plan) => {
                Ok(Dispatch::confirmed(self.destination, plan.authorize(now)?))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::execute::Success;
    use crate::control::execute::tests::{AT, call, decision, ok};
    use cloud_sdk::operation::ExecutionPermitError;

    fn prepared<'a>(storage: &'a mut PlanStorage, body: Option<&'a [u8]>) -> ConfirmedPlan<'a> {
        let mut request = call(Risk::Mutation, Success::Empty204);
        request.body = body;
        let plan = ok(request.plan(decision(Risk::Mutation), storage));
        let Authority::Confirmed(plan) = plan.authority else {
            unreachable!("not a permit plan")
        };
        plan
    }

    #[test]
    fn digest_binds_exact_bytes_including_the_body_presence_header_and_clears_on_drop() {
        for (original, changed) in [
            (Some(b"{}".as_slice()), Some(b"[]".as_slice())),
            (None, Some(b"")),
        ] {
            let mut first = PlanStorage::new();
            let mut second = PlanStorage::new();
            let mut third = PlanStorage::new();
            {
                let mut plan = prepared(&mut first, original);
                let other = prepared(&mut second, changed);
                let same = prepared(&mut third, original);
                let mut permit = ok(plan.authorize(AT(1)));
                assert_eq!(
                    permit.begin_for(&other, AT(2)).err(),
                    Some(ExecutionPermitError::FingerprintMismatch)
                );
                drop(ok(permit.begin_for(&same, AT(2))));
            }
            for storage in [first, second, third] {
                assert_eq!(storage.digest, [0; fingerprint::DIGEST_BYTES]);
            }
        }
    }
}
