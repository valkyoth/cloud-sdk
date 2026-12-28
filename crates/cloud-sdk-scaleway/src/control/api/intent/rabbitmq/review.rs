use super::*;

/// Explicit network choice. Review public exposure independently of IAM.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RabbitMqAccess<'a> {
    /// Authorize exposure to the public Internet.
    Public,
    /// One verified Private Network in this project, with direct connectivity.
    Private {
        /// Independently selected Private Network UUID.
        network: &'a str,
        /// Independently checked owning project.
        project: ProjectId<'a>,
        /// Verified region of that network.
        region: Region,
        /// Whether DHCP is enabled. Required for attachment.
        dhcp: bool,
    },
}

/// Requested final capacity with fresh catalog and independent project limits.
/// Inspect the exact version, node type, volume kind and any fees first.
#[derive(Clone, Copy)]
pub struct RabbitMqCapacity<'a> {
    /// A matching item from ListNodeTypes.
    pub node: &'a View<'a, mq::NodeType>,
    /// Independently selected node type.
    pub node_type: &'a str,
    /// A matching item from ListVersions.
    pub release: &'a View<'a, mq::Version>,
    /// Independently selected major.minor version.
    pub version: &'a str,
    /// Trusted time checked against the end-of-life date.
    pub now: Timestamp,
    /// Explicitly allow a beta node type or beta engine version.
    pub allow_beta: bool,
    /// Selected volume type, `sbs_5k` or `sbs_15k`.
    pub storage: &'a str,
    /// Final volume bytes per node.
    pub bytes_per_node: u64,
    /// Final node count, not the increment.
    pub nodes: u32,
    /// Maximum final count after reviewing quota, topology and cost.
    pub max_nodes: u32,
    /// Maximum aggregate volume bytes after reviewing quota and cost.
    pub max_bytes: u64,
}

/// One specific MessageQ control change, in addition to the execution permit.
/// This contains no passwords and confers no authority to contact a cluster.
#[derive(Default, Clone, Copy)]
#[non_exhaustive]
pub enum RabbitMqChange<'a> {
    /// Inventory, one deployment, users or a protected CA download.
    #[default]
    Observe,
    /// Provision a new deployment, including an administrative user.
    Create {
        /// Exact deployment name.
        name: &'a str,
        /// User authorized for initial administrative access.
        admin: &'a str,
        /// Reviewed tags. Empty also permits omission.
        tags: &'a [&'a str],
        /// Exact reviewed capacity.
        capacity: &'a RabbitMqCapacity<'a>,
        /// All authorized endpoints, in request order.
        endpoints: &'a [RabbitMqAccess<'a>],
    },
    /// Approve exactly the supplied name or replacement tag set.
    Edit {
        /// New name; omit if unchanged.
        name: Option<&'a str>,
        /// New tag set. An empty slice clears all tags.
        tags: Option<&'a [&'a str]>,
    },
    /// Increase one capacity dimension. Never implies a version change.
    Upgrade(&'a RabbitMqCapacity<'a>),
    /// Destroy the selected deployment after reviewing backups and data loss.
    Delete {
        /// Independently confirmed deployment name.
        name: &'a str,
    },
    /// Attach an additional reviewed public or private endpoint.
    AddEndpoint(RabbitMqAccess<'a>),
    /// Remove one observed endpoint while retaining another usable one.
    RemoveEndpoint {
        /// Endpoint UUID, not the deployment UUID.
        id: &'a str,
        /// Exact network exposure being removed.
        access: RabbitMqAccess<'a>,
    },
    /// Create a deployment user after reviewing access consequences.
    AddUser(&'a str),
    /// Rotate exactly this user's password, invalidating prior credentials.
    RotatePassword(&'a str),
    /// Delete one user while retaining a separately verified access path.
    RemoveUser {
        /// Exact username selected for deletion.
        username: &'a str,
        /// Distinct account from this deployment. Verify its privileges separately.
        retained: &'a View<'a, mq::User>,
    },
}

/// Caller-supplied binding. The default grants nothing. A borrowed view from
/// another project or region cannot authorize changes to this deployment.
#[derive(Default, Clone, Copy)]
#[must_use]
pub struct RabbitMqReview<'a> {
    pub(super) operation: &'static str,
    pub(super) account: Option<AccountScope<'a>>,
    pub(super) region: Option<Region>,
    pub(super) deployment: Option<&'a str>,
    pub(super) current: Option<&'a View<'a, mq::Deployment>>,
    pub(super) change: RabbitMqChange<'a>,
}

impl<'a> RabbitMqReview<'a> {
    /// Supply the selected deployment ID even when only an endpoint ID
    /// is on the wire. Use `None` for catalogs, list deployments and creation.
    pub fn for_operation<O: Operation>(
        account: AccountScope<'a>,
        region: Region,
        deployment: Option<&'a str>,
    ) -> Self {
        Self {
            operation: O::ID,
            account: Some(account),
            region: Some(region),
            deployment,
            ..Self::default()
        }
    }

    /// Select a single action. Existing-deployment mutations also need `current`.
    pub const fn change(mut self, action: RabbitMqChange<'a>) -> Self {
        self.change = action;
        self
    }

    /// Supply a fresh scoped deployment observation for existing mutations,
    /// listing users or downloading the CA. This is not a remote lock.
    pub const fn current(mut self, deployment: &'a View<'a, mq::Deployment>) -> Self {
        self.current = Some(deployment);
        self
    }
}

impl<'a> Intent<'a> {
    /// Replace the previous product approval with exactly this MessageQ review.
    pub const fn rabbitmq(mut self, review: &'a RabbitMqReview<'a>) -> Self {
        self.approval = Approval::RabbitMq(review);
        self
    }
}
