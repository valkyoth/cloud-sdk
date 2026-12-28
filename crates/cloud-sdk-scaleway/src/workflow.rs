//! Scaleway request review, consuming dispatch and resource workflows.
//!
//! Generated operations build an [`OperationPolicy`] from their own
//! descriptor, then [bind](OperationPolicy::bind) their final prepared
//! request. Only ordinary inventory reads can skip confirmation. Neither a
//! local permit nor a successful HTTP response proves a remote postcondition.
//! No automatic retries, resource lookups, task polling or scheduling.

mod batch;
mod dispatch;
mod permit;
mod plan;
mod policy;
mod task;

pub use batch::{Batch, BatchError, BatchReport, BatchSummary, ItemOutcome, MAX_BATCH_ITEMS};
pub use dispatch::{Attempt, ReadRequest};
pub use permit::{Delivery, Permit, Reconciliation, Resolution};
pub use plan::{Approval, Confirmation, ConfirmedPlan, RemoteState, Replay, Review};
pub use policy::{BoundOperation, OperationPolicy, Risk, WorkflowKey, WorkflowScope};
pub use task::{TaskKey, TaskObservation, TaskState, TaskStop, TaskWaiter, WaitError};

use core::fmt;

/// Local validation failed before authority was constructed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum WorkflowError {
    /// Provider, service, operation, method or prepared metadata changed.
    OperationMismatch,
    /// The operation cannot take the unconfirmed inventory-read path.
    ConfirmationRequired,
    /// An ordinary read cannot be converted into a mutation plan.
    UnnecessaryConfirmation,
    /// The acknowledgement did not cover the exact impact and cost.
    WrongApproval,
    /// A scope or destination conflicts with the prepared policy.
    ScopeMismatch,
    /// No effective change was reviewed.
    NoChange,
    /// A required remote precondition is missing or unsatisfied.
    Precondition,
    /// The operation, request body or caller budget forbids repetition.
    ReplayForbidden,
}

impl fmt::Display for WorkflowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::OperationMismatch => "prepared operation differs from Scaleway policy",
            Self::ConfirmationRequired => "Scaleway operation requires explicit confirmation",
            Self::UnnecessaryConfirmation => "ordinary reads do not accept mutation authority",
            Self::WrongApproval => "Scaleway operation risk differs from confirmation",
            Self::ScopeMismatch => "Scaleway workflow scope mismatch",
            Self::NoChange => "the reviewed operation would have no effect",
            Self::Precondition => "Scaleway remote precondition not satisfied",
            Self::ReplayForbidden => "Scaleway operation forbids the requested replay",
        })
    }
}

impl core::error::Error for WorkflowError {}

#[cfg(test)]
mod tests;
