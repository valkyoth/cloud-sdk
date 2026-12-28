use super::*;
use crate::control::k8s::v1::api::{Cluster, Node, Pool};
use crate::workflow::TaskState;
use cloud_sdk::async_resource::AsyncResourceStatus as Status;

/// Kubernetes lifecycle evidence. A successful HTTP exchange does not mean
/// the desired release or an associated pool has reached readiness.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum KubeState {
    /// Explicit readiness without a reported resource error.
    Ready,
    /// Provisioning, draining, replacing, scaling or upgrading.
    Pending,
    /// The provider explicitly reports deletion.
    Deleted,
    /// A resource needs intervention before work can continue.
    Intervention,
    /// An error or warning requires reconciliation, not automatic retry.
    Failed,
    /// The provider's state is not understood.
    Unknown,
}

impl KubeState {
    /// Classify a checked cluster, independently of its associated pools.
    pub fn cluster(item: &View<'_, Cluster>) -> Result<Self> {
        item.get(Cluster::STATUS)?.required()?.inspect(|v| match v {
            "ready" => Self::Ready,
            "creating" | "updating" | "deleting" => Self::Pending,
            "deleted" => Self::Deleted,
            "locked" | "pool_required" => Self::Intervention,
            _ => Self::Unknown,
        })
    }

    /// Check a pool. A non-empty error overrides even a ready status.
    pub fn pool(item: &View<'_, Pool>) -> Result<Self> {
        if let Presence::Value(message) = item.get(Pool::ERROR_MESSAGE)?
            && message.inspect(|v| !v.is_empty())?
        {
            return Ok(Self::Failed);
        }
        item.get(Pool::STATUS)?.required()?.inspect(|v| match v {
            "ready" => Self::Ready,
            "scaling" | "upgrading" | "deleting" => Self::Pending,
            "deleted" => Self::Deleted,
            "warning" => Self::Failed,
            "locked" => Self::Intervention,
            _ => Self::Unknown,
        })
    }

    /// Check a node. Creation errors and non-empty errors stop the waiter.
    pub fn node(item: &View<'_, Node>) -> Result<Self> {
        if let Presence::Value(message) = item.get(Node::ERROR_MESSAGE)?
            && message.inspect(|v| !v.is_empty())?
        {
            return Ok(Self::Failed);
        }
        item.get(Node::STATUS)?.required()?.inspect(|v| match v {
            "ready" => Self::Ready,
            "creating" | "registering" | "starting" | "upgrading" | "rebooting" | "deleting" => {
                Self::Pending
            }
            "deleted" => Self::Deleted,
            "creation_error" => Self::Failed,
            "locked" | "not_ready" => Self::Intervention,
            _ => Self::Unknown,
        })
    }

    /// Check the exact upgrade target and every independently expected
    /// pool, including pools from later pages. Pass two empty slices only
    /// for a control-plane-only operation. No hidden fetching or retry.
    pub fn rollout(
        id: ResourceId<'_>,
        target: &str,
        control: &View<'_, Cluster>,
        expected: &[ResourceId<'_>],
        pools: &[View<'_, Pool>],
    ) -> Result<Self> {
        cluster::version(target)?;
        if expected.len() > 500 {
            return Err(ContractError::Limit);
        }
        if !control
            .get(Cluster::ID)?
            .required()?
            .inspect(|v| v == id.as_str())?
            || pools.len() != expected.len()
        {
            return Err(ContractError::Scope);
        }
        let mut state = Self::cluster(control)?;
        if state == Self::Ready
            && !control
                .get(Cluster::VERSION)?
                .required()?
                .inspect(|v| v == target)?
        {
            state = Self::Pending;
        }
        for (i, pool) in pools.iter().enumerate() {
            if expected.iter().take(i).any(|p| Some(p) == expected.get(i)) {
                return Err(ContractError::Duplicate);
            }
            if !pool
                .get(Pool::CLUSTER_ID)?
                .required()?
                .inspect(|v| v == id.as_str())?
                || !pool.get(Pool::REGION)?.required()?.inspect(|region| {
                    control
                        .get(Cluster::REGION)?
                        .required()?
                        .inspect(|v| v == region)
                })??
            {
                return Err(ContractError::Scope);
            }
            let ident = pool.get(Pool::ID)?.required()?;
            if !ident.inspect(|value| expected.iter().any(|e| e.as_str() == value))? {
                return Err(ContractError::Scope);
            }
            for other in pools.iter().take(i) {
                if ident.inspect(|id| other.get(Pool::ID)?.required()?.inspect(|v| v == id))?? {
                    return Err(ContractError::Duplicate);
                }
            }
            let next = Self::pool(pool)?;
            if matches!(state, Self::Ready | Self::Pending) {
                if next != Self::Ready {
                    state = next;
                } else if !pool
                    .get(Pool::VERSION)?
                    .required()?
                    .inspect(|v| v == target)?
                {
                    state = Self::Pending;
                }
            }
        }
        Ok(state)
    }

    /// Map an observation to the shared bounded TaskWaiter. Pass `true`
    /// only when expecting explicit deletion, never for a missing GET.
    #[must_use]
    pub const fn task(self, deleting: bool) -> TaskState {
        TaskState::Known(match self {
            Self::Ready if !deleting => Status::Succeeded,
            Self::Deleted if deleting => Status::Succeeded,
            Self::Pending | Self::Ready => Status::Running,
            Self::Deleted | Self::Failed => Status::Failed,
            Self::Intervention => Status::WaitingForInput,
            Self::Unknown => return TaskState::Unknown,
        })
    }
}
