use super::*;

/// Explicit network choice. The public route is not protected by a SearchDB
/// IP allowlist. Check all external access controls before approving it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OpenSearchAccess<'a> {
    /// Authorize exposure to the public Internet.
    Public,
    /// One verified Private Network in this project, with direct connectivity.
    Private {
        /// Independently selected Private Network UUID.
        network: &'a str,
        /// Verified region of that network.
        region: Region,
        /// Whether DHCP is enabled. Required for attachment.
        dhcp: bool,
    },
}

/// Requested final capacity with fresh catalog and independent project limits.
/// Inspect the exact version, node type, volume kind and any fees first.
#[derive(Clone, Copy)]
pub struct OpenSearchCapacity<'a> {
    /// A matching item from ListNodeTypes.
    pub node: &'a View<'a, db::NodeType>,
    /// Independently selected node type.
    pub node_type: &'a str,
    /// A matching item from ListVersions.
    pub release: &'a View<'a, db::Version>,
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

/// One specific SearchDB control change, in addition to the execution permit.
/// This contains no passwords and confers no authority to contact a cluster.
#[derive(Default, Clone, Copy)]
#[non_exhaustive]
pub enum OpenSearchChange<'a> {
    /// Inventory, one deployment, users or a protected CA download.
    #[default]
    Observe,
    /// Provision a new deployment, including an administrative user.
    Create {
        /// Exact deployment name.
        name: &'a str,
        /// User authorized for initial administrative access.
        admin: &'a str,
        /// Exact reviewed capacity.
        capacity: &'a OpenSearchCapacity<'a>,
        /// All authorized endpoints, in request order.
        endpoints: &'a [OpenSearchAccess<'a>],
    },
    /// Approve exactly the supplied name or replacement tag set.
    Edit {
        /// New name; omit if unchanged.
        name: Option<&'a str>,
        /// New tag set. An empty slice clears all tags.
        tags: Option<&'a [&'a str]>,
    },
    /// Increase one capacity dimension. Never implies a version change.
    Upgrade(&'a OpenSearchCapacity<'a>),
    /// Destroy the selected deployment after reviewing backups and data loss.
    Delete {
        /// Independently confirmed deployment name.
        name: &'a str,
    },
    /// Attach an additional reviewed public or private endpoint.
    AddEndpoint(OpenSearchAccess<'a>),
    /// Remove one observed endpoint while retaining another usable one.
    RemoveEndpoint {
        /// Endpoint UUID, not the deployment UUID.
        id: &'a str,
        /// Exact network exposure being removed.
        access: OpenSearchAccess<'a>,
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
        retained: &'a View<'a, db::User>,
    },
}

/// Caller-supplied binding. The default grants nothing. A borrowed view from
/// another project or region cannot authorize changes to this deployment.
#[derive(Default, Clone, Copy)]
#[must_use]
pub struct OpenSearchReview<'a> {
    pub(super) operation: &'static str,
    pub(super) account: Option<AccountScope<'a>>,
    pub(super) region: Option<Region>,
    pub(super) deployment: Option<&'a str>,
    pub(super) current: Option<&'a View<'a, db::Deployment>>,
    pub(super) change: OpenSearchChange<'a>,
}

impl<'a> OpenSearchReview<'a> {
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
    pub const fn change(mut self, action: OpenSearchChange<'a>) -> Self {
        self.change = action;
        self
    }

    /// Supply a fresh scoped deployment observation. This is not a remote lock.
    pub const fn current(mut self, deployment: &'a View<'a, db::Deployment>) -> Self {
        self.current = Some(deployment);
        self
    }
}

impl<'a> Intent<'a> {
    /// Replace the previous product approval with exactly this SearchDB review.
    pub const fn opensearch(mut self, review: &'a OpenSearchReview<'a>) -> Self {
        self.approval = Approval::OpenSearch(review);
        self
    }
}
