use super::*;
use crate::workflow::TaskState;
use cloud_sdk::async_resource::AsyncResourceStatus as Status;

/// Kafka state derived from checked response fields. Delivery of a mutation
/// does not mean provisioning, deletion or credential rotation is complete.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum KafkaState {
    /// Explicit ready status.
    Ready,
    /// Creating, upgrading or configuring.
    Pending,
    /// Deletion was requested. This is not proof of absence.
    Deleting,
    /// Locked or stopped; reconcile before continuing.
    Intervention,
    /// Provider reports an error.
    Failed,
    /// Unrecognized status: never infer success.
    Unknown,
}

fn identity(
    project: ProjectId<'_>,
    cluster: ResourceId<'_>,
    region: Region,
    item: &View<'_, k::Cluster>,
) -> Result<()> {
    if !item
        .get(k::Cluster::ID)?
        .required()?
        .inspect(|v| v == cluster.as_str())?
        || !item
            .get(k::Cluster::PROJECT_ID)?
            .required()?
            .inspect(|v| v == project.as_str())?
        || !item
            .get(k::Cluster::REGION)?
            .required()?
            .inspect(|v| v == region.as_str())?
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn ready(
    s: Subject<'_>,
    cluster: ResourceId<'_>,
    observed: &View<'_, k::Cluster>,
) -> Result<()> {
    let project = s.account().project().ok_or(ContractError::Scope)?;
    identity(project, cluster, region(s)?, observed)?;
    if let Some(org) = s.account().organization()
        && !observed
            .get(k::Cluster::ORGANIZATION_ID)?
            .required()?
            .inspect(|v| v == org.as_str())?
    {
        return Err(ContractError::Scope);
    }
    if KafkaState::cluster(observed)? != KafkaState::Ready {
        return Err(ContractError::Intent);
    }
    Ok(())
}

impl KafkaState {
    /// Classify any checked cluster, without asserting a target was reached.
    pub fn cluster(item: &View<'_, k::Cluster>) -> Result<Self> {
        item.get(k::Cluster::STATUS)?
            .required()?
            .inspect(|s| match s {
                "ready" => Self::Ready,
                "creating" | "configuring" | "upgrading" => Self::Pending,
                "deleting" => Self::Deleting,
                "locked" | "stopped" => Self::Intervention,
                "error" => Self::Failed,
                _ => Self::Unknown,
            })
    }

    /// Check the exact parent, release and capacity before signaling progress
    /// to a bounded waiter. Stale ready data cannot count as completion.
    pub fn rollout(
        project: ProjectId<'_>,
        cluster: ResourceId<'_>,
        plan: &KafkaPlan<'_>,
        item: &View<'_, k::Cluster>,
    ) -> Result<Self> {
        plan.total_bytes()?;
        identity(project, cluster, Region::FrPar, item)?;
        if !item
            .get(k::Cluster::NODE_TYPE)?
            .required()?
            .inspect(|v| v == plan.node_type)?
            || item.get(k::Cluster::NODE_AMOUNT)?.required()? != plan.brokers
        {
            return Err(ContractError::Scope);
        }
        let state = Self::cluster(item)?;
        if state != Self::Ready {
            return Ok(state);
        }
        let placement = match item.get(k::Cluster::MONO_AZ)? {
            Presence::Value(az) => KafkaPlacement::Single(
                az.get(k::ClusterMonoAZDetails::ZONE)?
                    .required()?
                    .inspect(Zone::parse)?
                    .map_err(|_| ContractError::Value)?,
            ),
            _ => KafkaPlacement::Multi,
        };
        let disk = item.get(k::Cluster::VOLUME)?.required()?;
        if placement != plan.placement
            || !disk
                .get(k::Volume::TYPE_)?
                .required()?
                .inspect(|s| s == plan.volume_type)?
        {
            return Err(ContractError::Scope);
        }
        let endpoints = item.get(k::Cluster::ENDPOINTS)?.required()?;
        if endpoints.is_empty() || endpoints.len() != plan.networks.len() {
            return Err(ContractError::Scope);
        }
        for endpoint in endpoints.iter() {
            let private = endpoint?.get(k::Endpoint::PRIVATE_NETWORK)?.required()?;
            if !private
                .get(k::EndpointPrivateNetworkDetails::PRIVATE_NETWORK_ID)?
                .required()?
                .inspect(|v| plan.networks.iter().any(|id| id.as_str() == v))?
            {
                return Err(ContractError::Scope);
            }
        }
        if disk.get(k::Volume::SIZE_BYTES)?.required()? != plan.bytes_per_broker
            || !item
                .get(k::Cluster::VERSION)?
                .required()?
                .inspect(|s| s == plan.version)?
        {
            return Ok(Self::Pending);
        }
        Ok(Self::Ready)
    }

    /// Convert a rollout observation to the shared task waiter. This is not
    /// a deletion waiter: deletion requires a separate absence check.
    #[must_use]
    pub const fn task(self) -> TaskState {
        TaskState::Known(match self {
            Self::Ready => Status::Succeeded,
            Self::Pending => Status::Running,
            Self::Intervention => Status::WaitingForInput,
            Self::Failed | Self::Deleting => Status::Failed,
            Self::Unknown => return TaskState::Unknown,
        })
    }
}
