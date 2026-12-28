use super::*;

/// A prior deployment observation. This cannot exclude concurrent server changes.
#[derive(Clone, Copy)]
pub struct Existing<'a> {
    /// Exact deployment ID.
    pub id: ResourceId<'a>,
    /// Independently checked state.
    pub state: State,
}

/// Deployment status observed on a checked Warehouse representation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum State {
    /// Serving traffic.
    Ready,
    /// Stopped and eligible for an explicit start.
    Stopped,
    /// Creation, reconfiguration or state transition.
    Pending,
    /// Locked by the service.
    Locked,
    /// Deletion in progress.
    Deleting,
    /// Reported error, including an unavailable encryption key.
    Failed,
    /// Future or unknown status. Never approval.
    Unknown,
}

/// Full resource envelope, including immutable topology.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Sizing {
    /// Minimum CPU count.
    pub minimum: u32,
    /// Maximum CPU count.
    pub maximum: u32,
    /// Number of replicas.
    pub replicas: u32,
    /// Number of shards.
    pub shards: u32,
    /// RAM per CPU, in GB.
    pub ram_per_cpu: u32,
}

/// One network association. No authority to connect to the returned service.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Exposure<'a> {
    /// Deliberately allow an internet-facing endpoint.
    Public,
    /// Bind one exact private network.
    Private(ResourceId<'a>),
}

/// A single Warehouse v1beta1 effect. Password values stay out of the review.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum Action<'a> {
    /// Provision a ClickHouse deployment with exactly these associations.
    Create {
        /// Reviewed display name.
        name: &'a str,
        /// Selected catalog version.
        version: &'a str,
        /// Full capacity and cost envelope.
        sizing: Sizing,
        /// Ordered public and private network decisions.
        endpoints: &'a [Exposure<'a>],
        /// Enabled symmetric encryption key in the selected project, or explicit omission.
        kms: Option<ResourceId<'a>>,
        /// Optional tiered storage migration threshold.
        move_factor: Option<f64>,
    },
    /// Compare a patch against complete independently observed and desired sizes.
    Update {
        /// Deployment eligible for change.
        deployment: Existing<'a>,
        /// Current capacity.
        before: Sizing,
        /// Expected capacity after applying the patch.
        after: Sizing,
        /// Optional tiered storage threshold change.
        move_factor: Option<f64>,
    },
    /// Start a stopped deployment and resume charges.
    Start(Existing<'a>),
    /// Request a stop, not proof that billing or execution stopped.
    Stop(Existing<'a>),
    /// Remove the deployment and its data.
    Delete(Existing<'a>),
    /// Create a database on the exact deployment.
    CreateDatabase(Existing<'a>, &'a str),
    /// Drop exactly this database and its data.
    DeleteDatabase(Existing<'a>, &'a str),
    /// Create this user, explicitly deciding administrator access.
    CreateUser(Existing<'a>, &'a str, bool),
    /// Change one user, with independent password and privilege decisions.
    UpdateUser {
        /// Parent deployment.
        deployment: Existing<'a>,
        /// User name, not a UUID.
        name: &'a str,
        /// Whether a new password is provided.
        rotate: bool,
        /// Administrator change, if any.
        admin: Option<bool>,
    },
    /// Revoke this exact account.
    DeleteUser(Existing<'a>, &'a str),
    /// Add one reviewed endpoint.
    CreateEndpoint(Existing<'a>, Exposure<'a>),
    /// Endpoint ID verified on this deployment before removing access.
    DeleteEndpoint(Existing<'a>, ResourceId<'a>),
}
