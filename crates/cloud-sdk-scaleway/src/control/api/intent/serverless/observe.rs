use super::*;
use crate::control::functions::v1beta1::api as functions;

/// Reported lifecycle, not a local lock or a promise of eventual success.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Deployment {
    /// Created, not necessarily deployed.
    Created,
    /// Asynchronous operation in progress.
    Pending,
    /// The provider reports readiness.
    Ready,
    /// Service-side lock.
    Locked,
    /// Removal in progress.
    Deleting,
    /// Failed; reconcile any partially applied changes.
    Failed,
    /// A new or unrecognized state is never approval.
    Unknown,
}

pub(super) fn state(raw: &str) -> Deployment {
    match raw {
        "ready" => Deployment::Ready,
        "created" => Deployment::Created,
        "creating" | "pending" => Deployment::Pending,
        "locked" => Deployment::Locked,
        "deleting" => Deployment::Deleting,
        "error" => Deployment::Failed,
        _ => Deployment::Unknown,
    }
}

macro_rules! observations {
    ($($model:ty),+ $(,)?)=>{
        $(impl View<'_,$model>{
            /// Inspect this resource's status without polling or invoking it.
            pub fn deployment(&self)->Result<Deployment>{
                self.get(<$model>::STATUS)?.required()?.inspect(state)
            }
        })+
    };
}
observations!(
    functions::Function,
    functions::Namespace,
    functions::Cron,
    functions::Domain,
    functions::Trigger,
    functions::Token
);
