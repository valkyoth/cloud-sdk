use super::ProviderError;
use crate::endpoint::EndpointError;
use crate::progress::ProgressError;
use crate::workflow::WorkflowError;
use cloud_sdk::operation::{
    ExecutionPermitError, PermitExecutionError, PlanFingerprintBuildError, PreparedExecutionError,
};
use cloud_sdk::transport::{DeliveryClassified, DeliveryPhase, StatusCode};
use core::{convert::Infallible, fmt};

/// Local failure before a generated request can be sent.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub enum PlanError {
    /// Invalid route, account, target or authentication binding.
    Endpoint(EndpointError),
    /// Inconsistent operation metadata, body or response policy.
    Policy,
    /// Request or canonical review input exceeded a local bound.
    Limit,
    /// Canonical scratch could not be allocated.
    Allocation,
    /// Impact, scope, cost or observed prerequisites were not approved.
    Workflow(WorkflowError),
    /// The neutral canonical plan could not be fingerprinted.
    Fingerprint(PlanFingerprintBuildError<Infallible>),
    /// Authority was invalid, expired or already issued.
    Authorization(ExecutionPermitError),
}

impl From<EndpointError> for PlanError {
    fn from(value: EndpointError) -> Self {
        Self::Endpoint(value)
    }
}

impl From<WorkflowError> for PlanError {
    fn from(value: WorkflowError) -> Self {
        Self::Workflow(value)
    }
}

impl From<ExecutionPermitError> for PlanError {
    fn from(value: ExecutionPermitError) -> Self {
        Self::Authorization(value)
    }
}

impl fmt::Display for PlanError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Endpoint(error) => return error.fmt(out),
            Self::Policy => "inconsistent control operation policy",
            Self::Limit => "control operation exceeds its size limit",
            Self::Allocation => "control plan allocation failed",
            Self::Workflow(error) => return error.fmt(out),
            Self::Fingerprint(error) => return error.fmt(out),
            Self::Authorization(error) => return error.fmt(out),
        })
    }
}

impl core::error::Error for PlanError {}

/// A checked execution failed. A decoded provider error is additional evidence,
/// never a replacement for the neutral delivery classification or disposition.
#[non_exhaustive]
pub enum ExecuteError<E> {
    /// The client had a different account, route or endpoint.
    Destination,
    /// No reservation was available for this dispatch.
    Authorization(ExecutionPermitError),
    /// The direct read failed.
    Read {
        /// Original prepared execution error.
        execution: PreparedExecutionError<E>,
        /// Bounded provider evidence, only when raw admission succeeded.
        provider: Option<ProviderError>,
    },
    /// The confirmed operation failed.
    Permit {
        /// Original execution error and exact permit disposition.
        execution: PermitExecutionError<E>,
        /// Bounded provider evidence, only when raw admission succeeded.
        provider: Option<ProviderError>,
    },
    /// A checked HTTP success carried invalid response metadata.
    Metadata {
        /// Actual HTTP success status, not proof of remote completion.
        status: StatusCode,
        /// Invalid total or retry information.
        error: ProgressError,
    },
}

impl<E> ExecuteError<E> {
    /// A 202 acknowledged the request, but the operation is not complete.
    /// Reconcile confirmed effects before considering a new plan.
    #[must_use]
    pub const fn is_pending(&self) -> bool {
        matches!(self.status(), Some(StatusCode::ACCEPTED))
    }

    /// Inspect provider evidence without logging the original response.
    #[must_use]
    pub const fn provider(&self) -> Option<&ProviderError> {
        match self {
            Self::Read { provider, .. } | Self::Permit { provider, .. } => provider.as_ref(),
            _ => None,
        }
    }

    /// The underlying execution failure, including when observation was suppressed.
    #[must_use]
    pub const fn execution(&self) -> Option<&PreparedExecutionError<E>> {
        match self {
            Self::Read { execution, .. } => Some(execution),
            Self::Permit { execution, .. } => Some(execution.execution()),
            _ => None,
        }
    }

    /// Status when known, including unobserved unexpected statuses.
    #[must_use]
    pub const fn status(&self) -> Option<StatusCode> {
        if let Self::Metadata { status, .. } = self {
            Some(*status)
        } else if let Some(PreparedExecutionError::UnexpectedStatus(status)) = self.execution() {
            Some(*status)
        } else {
            None
        }
    }
}

impl<E: DeliveryClassified> DeliveryClassified for ExecuteError<E> {
    fn delivery_phase(&self) -> DeliveryPhase {
        match self {
            Self::Destination | Self::Authorization(_) => DeliveryPhase::NotSent,
            Self::Read { execution, .. } => execution.delivery_phase(),
            Self::Permit { execution, .. } => execution.execution().delivery_phase(),
            Self::Metadata { .. } => DeliveryPhase::ResponseStarted,
        }
    }
}

impl<E> fmt::Display for ExecuteError<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_pending() {
            return out.write_str("control operation accepted but not complete");
        }
        match self {
            Self::Destination => {
                out.write_str("control client differs from the reviewed destination")
            }
            Self::Authorization(error) => error.fmt(out),
            Self::Read { execution, .. } => execution.fmt(out),
            Self::Permit { execution, .. } => execution.fmt(out),
            Self::Metadata { error, .. } => error.fmt(out),
        }
    }
}

impl<E> fmt::Debug for ExecuteError<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, out)
    }
}

impl<E> core::error::Error for ExecuteError<E> {}
