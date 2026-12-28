use super::*;
use crate::control::edge_services::v1beta1::api::{Pipeline, PipelineOutput, PurgeRequest};

/// Observed deployment state. HTTP success alone does not publish a configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EdgeDeployment {
    /// Explicitly ready with an observed empty list of issues.
    Ready,
    /// Deployment is still in progress.
    Pending,
    /// The pipeline cannot currently be changed.
    Locked,
    /// Warning or a ready state contradicted by reported issues.
    Review,
    /// Configuration or deployment failed. Reconcile before any further changes.
    Failed,
    /// Unknown status or insufficient evidence for readiness.
    Unknown,
}

macro_rules! deployment {
    ($model:ident) => {
        impl View<'_, $model> {
            /// Read the pipeline state without polling or assuming that all stages deployed.
            pub fn edge_deployment(&self) -> Result<EdgeDeployment> {
                let errors = self.get($model::ERRORS)?;
                self.get($model::STATUS)?
                    .required()?
                    .inspect(|state| match state {
                        "ready" => match errors {
                            Presence::Value(list) if list.is_empty() => EdgeDeployment::Ready,
                            Presence::Value(_) => EdgeDeployment::Review,
                            _ => EdgeDeployment::Unknown,
                        },
                        "pending" => EdgeDeployment::Pending,
                        "locked" => EdgeDeployment::Locked,
                        "warning" => EdgeDeployment::Review,
                        "error" => EdgeDeployment::Failed,
                        _ => EdgeDeployment::Unknown,
                    })
            }
        }
    };
}
deployment!(Pipeline);
deployment!(PipelineOutput);

/// Progress of a specific cache invalidation. Only `Done` confirms completion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EdgePurgeState {
    /// The service reports the purge completed.
    Done,
    /// Acknowledged, not yet complete.
    Pending,
    /// The service reports failure; do not assume nothing was purged.
    Failed,
    /// Unrecognized status.
    Unknown,
}

impl View<'_, PurgeRequest> {
    /// Inspect a purge status without starting another purge or polling.
    pub fn edge_purge_state(&self) -> Result<EdgePurgeState> {
        self.get(PurgeRequest::STATUS)?
            .required()?
            .inspect(|s| match s {
                "done" => EdgePurgeState::Done,
                "pending" => EdgePurgeState::Pending,
                "error" => EdgePurgeState::Failed,
                _ => EdgePurgeState::Unknown,
            })
    }
}
