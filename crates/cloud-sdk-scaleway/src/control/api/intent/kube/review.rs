use super::*;

/// Independent observations and acknowledgements for a single Kubernetes
/// control operation. Not a grant of transport, pricing or IAM authority.
#[must_use]
#[derive(Default, Clone, Copy)]
pub struct KubeReview<'a> {
    operation: &'static str,
    project: Option<ProjectId<'a>>,
    region: Option<Region>,
    pub(super) cluster: Option<ResourceId<'a>>,
    pub(super) pool: Option<ResourceId<'a>>,
    node: Option<ResourceId<'a>>,
    acl: Option<ResourceId<'a>>,
    pub(super) offer: Option<&'a str>,
    pub(super) capacity: u32,
    pub(super) reserved: u32,
    pub(super) network: Option<ResourceId<'a>>,
    pub(super) cni: Option<&'a str>,
    pub(super) version: Option<&'a str>,
    pub(super) current: Option<&'a str>,
    pub(super) upgrade_pools: bool,
    pub(super) ticket: bool,
    pub(super) pools: &'a [KubePool<'a>],
    pub(super) rules: Option<&'a [KubeAcl<'a>]>,
    pub(super) broad: bool,
    pub(super) control: bool,
    pub(super) tuning: bool,
    pub(super) data: bool,
    pub(super) disruptive: bool,
    replace: bool,
    cascade: bool,
    revoke: bool,
    skip_drain: bool,
    config: Option<(bool, bool)>,
    key: Option<&'a str>,
}

impl<'a> Intent<'a> {
    /// Confirm only this review. Any previous product approval is replaced.
    pub const fn kubernetes(mut self, review: &'a KubeReview<'a>) -> Self {
        self.approval = Approval::Kube(review);
        self
    }
}

impl<'a> KubeReview<'a> {
    /// Verify the parent cluster belongs to this project and region.
    /// Use `None` only for creation. Check current status before any write.
    pub fn new<O: Operation>(
        project: ProjectId<'a>,
        region: Region,
        cluster: Option<ResourceId<'a>>,
    ) -> Self {
        Self {
            operation: O::ID,
            project: Some(project),
            region: Some(region),
            cluster,
            ..Self::default()
        }
    }

    /// Bind an existing pool after independently checking its parent.
    pub const fn pool(mut self, pool: ResourceId<'a>) -> Self {
        self.pool = Some(pool);
        self
    }

    /// Bind an existing node to the pool passed to `pool`.
    pub const fn node(mut self, node: ResourceId<'a>) -> Self {
        self.node = Some(node);
        self
    }

    /// Confirm the exact ACL deletion target and independent recovery access.
    pub const fn acl(mut self, acl: ResourceId<'a>) -> Self {
        self.acl = Some(acl);
        self
    }

    /// Confirm offer availability, commitment and pricing. Pass its maximum
    /// node count and peak reservations of all pools **other** than those
    /// being reviewed. Include upgrade surge and autoscaling headroom.
    pub const fn offer(mut self, name: &'a str, max_nodes: u32, reserved: u32) -> Self {
        self.offer = Some(name);
        self.capacity = max_nodes;
        self.reserved = reserved;
        self
    }

    /// Check the version and CNI against the current regional catalog.
    /// For pool operations use the existing cluster's version and CNI.
    pub const fn release(mut self, version: &'a str, cni: &'a str) -> Self {
        self.version = Some(version);
        self.cni = Some(cni);
        self
    }

    /// Acknowledge a support ticket for running without a managed CNI.
    pub const fn unmanaged_cni(mut self) -> Self {
        self.ticket = true;
        self
    }

    /// Check the immutable cluster network and all conflicting VPC routes,
    /// subnet allocations and firewall dependencies before provisioning.
    pub const fn network(mut self, network: ResourceId<'a>) -> Self {
        self.network = Some(network);
        self
    }

    /// Confirm every proposed pool in order. For a pool update or upgrade
    /// include just that pool. For a cluster upgrade with automatic pool
    /// upgrades include every existing pool and its rolling upgrade budget.
    pub const fn pools(mut self, pools: &'a [KubePool<'a>]) -> Self {
        self.pools = pools;
        self
    }

    /// Confirm the observed current version and whether to upgrade associated
    /// pools. Use `release` for the target supported by this cluster. For a
    /// pool use its current version, `false` and the cluster's exact release.
    pub const fn upgrade(mut self, from: &'a str, include_pools: bool) -> Self {
        self.current = Some(from);
        self.upgrade_pools = include_pools;
        self
    }

    /// Check OIDC, admission, SANs, feature gates and auto-upgrade choices,
    /// including the compatibility of the entire replacement configuration.
    pub const fn control_settings(mut self) -> Self {
        self.control = true;
        self
    }

    /// Accept changes to the complete set of supplied labels, taints or
    /// ACLs, including removal of entries not present in the new set.
    pub const fn replace_all(mut self) -> Self {
        self.replace = true;
        self
    }

    /// Approve exactly these ACL additions or replacements, after checking
    /// existing rules, ACL availability and an independent path for recovery.
    pub const fn rules(mut self, items: &'a [KubeAcl<'a>]) -> Self {
        self.rules = Some(items);
        self
    }

    /// Accept all Scaleway ranges, worldwide reachability or clearing all ACLs.
    pub const fn broad_access(mut self) -> Self {
        self.broad = true;
        self
    }

    /// Confirm capacity to drain and reschedule or accept downtime, eviction
    /// and loss of local data. Review partial completion before another write.
    pub const fn disruption(mut self) -> Self {
        self.disruptive = true;
        self
    }

    /// Confirm a skip-drain request. The API currently documents this flag
    /// as inactive; it is not a guarantee of workload handling.
    pub const fn skip_drain(mut self) -> Self {
        self.skip_drain = true;
        self
    }

    /// Delete associated Load Balancers and Block Volumes with this cluster.
    pub const fn additional_resources(mut self) -> Self {
        self.cascade = true;
        self
    }

    /// Confirm revoking the old cluster admin token and reissuing kubeconfig.
    pub const fn revoke_admin(mut self) -> Self {
        self.revoke = true;
        self
    }

    /// Confirm whether to include the legacy token and whether to select
    /// the VPC endpoint. Prefer `kubeconfig(false, true)` and explicit redaction.
    pub const fn kubeconfig(mut self, include_token: bool, vpc: bool) -> Self {
        self.config = Some((include_token, vpc));
        self
    }

    /// Confirm retrieval of one specific key from the reviewed pool.
    pub const fn user_data_key(mut self, key: &'a str) -> Self {
        self.key = Some(key);
        self
    }

    /// Accept provision of protected data to pool nodes.
    pub const fn provision_user_data(mut self) -> Self {
        self.data = true;
        self
    }

    /// Check experimental kubelet overrides against the version's supported list.
    pub const fn kubelet_overrides(mut self) -> Self {
        self.tuning = true;
        self
    }

    pub(super) fn check(&self, s: Subject<'_>, spec: &Spec, op: &str) -> Result<()> {
        if spec.key != self.operation {
            return Err(ContractError::Intent);
        }
        if self.project != s.account().project() || self.region != Some(region(s)?) {
            return Err(ContractError::Scope);
        }
        if (op == "CreateCluster") != self.cluster.is_none() {
            return Err(ContractError::Scope);
        }
        let node = s.path("node_id").is_some();
        if node && self.pool.is_none() {
            return Err(ContractError::Scope);
        }
        for (key, expected) in [
            ("cluster_id", self.cluster),
            ("pool_id", self.pool),
            ("node_id", self.node),
            ("acl_id", self.acl),
        ] {
            if (key == "cluster_id" && s.path(key).is_none()) || (key == "pool_id" && node) {
                continue;
            }
            if text(s, key)? != expected.map(ResourceId::as_str) {
                return Err(ContractError::Scope);
            }
        }
        if matches!(spec.risk, Risk::BillableDestructive | Risk::Destructive) && !self.disruptive
            || matches!(
                op,
                "SetClusterACLRules" | "SetPoolLabels" | "SetPoolTaints" | "SetPoolStartupTaints"
            ) && !self.replace
            || op == "DeleteNode" && yes(s, "skip_drain") != self.skip_drain
            || op == "DeleteCluster" && yes(s, "with_additional_resources") != self.cascade
            || op == "ResetClusterAdminToken" && !self.revoke
            || op == "UpgradeCluster" && yes(s, "upgrade_pools") != self.upgrade_pools
            || op == "UpgradePool" && self.upgrade_pools
        {
            return Err(ContractError::Intent);
        }
        if op == "GetClusterKubeConfig" {
            let vpc = match text(s, "endpoint")? {
                Some("vpc") => true,
                None | Some("public") => false,
                _ => return Err(ContractError::Value),
            };
            if self.config != Some((!yes(s, "redacted"), vpc)) {
                return Err(ContractError::Intent);
            }
        }
        if op == "GetUserData" && text(s, "key")? != self.key {
            return Err(ContractError::Scope);
        }
        Ok(())
    }
}
