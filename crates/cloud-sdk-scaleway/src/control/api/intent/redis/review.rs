use super::*;
use model::{CreateCluster, ListClusterVersions, ListNodeTypes};

/// Effects that require acknowledgement beyond the operation risk and permit.
/// Not a grant of transport authority or proof of IAM permissions.
#[derive(Clone, Copy, Eq, PartialEq)]
#[non_exhaustive]
pub enum RedisEffect {
    /// Add a public endpoint, including the default on creation.
    PublicEndpoint,
    /// Accept an unencrypted or unspecified TLS configuration.
    AllowPlaintext,
    /// Add access outside the old networks or rely on empty/default ACLs.
    WidenAcl,
    /// Replace the complete access list, including removal of omitted entries.
    ReplaceAcls,
    /// Replace all endpoints, potentially changing addresses used by clients.
    ReplaceEndpoints,
    /// Remove all remaining connectivity.
    Disconnect,
    /// Replace the default username or password.
    ChangeCredentials,
    /// Invalidate the previous certificate and redistribute the new one.
    RotateCertificate,
    /// Accept that scaling out a TLS cluster will not renew its certificate.
    ScaleWithoutRenewal,
    /// Select a node type explicitly marked beta by the catalog.
    BetaNode,
    /// Replace configured settings, including any removed values.
    ReplaceSettings,
    /// Confirm provider-specific setting constraints that cannot be checked
    /// locally, such as a catalog-supplied regular expression.
    CheckedConstraints,
    /// Change persistence or eviction settings, or permanently delete a cluster.
    DataLoss,
}

/// Independent observations for a single zonal Redis management operation.
///
/// Use a new review after dispatch, cancellation or any remote change. These
/// borrowed snapshots cannot substitute for a fresh remote-state check.
#[must_use]
#[derive(Default, Clone, Copy)]
pub struct RedisReview<'a> {
    operation: &'static str,
    pub(super) target: Option<(ProjectId<'a>, Zone)>,
    cluster: Option<&'a ControlResponse<GetCluster>>,
    pub(super) versions: Option<&'a ControlResponse<ListClusterVersions>>,
    pub(super) nodes: Option<&'a ControlResponse<ListNodeTypes>>,
    pub(super) previous_nodes: Option<&'a ControlResponse<ListNodeTypes>>,
    effects: &'a [RedisEffect],
}

impl<'a> Intent<'a> {
    /// Replace the previous product decision with this Redis review.
    pub const fn redis(mut self, review: &'a RedisReview<'a>) -> Self {
        self.approval = Approval::Redis(review);
        self
    }
}

impl<'a> RedisReview<'a> {
    /// Select the independently approved project and zone of a new cluster.
    pub fn create(project: ProjectId<'a>, zone: Zone) -> Self {
        Self {
            operation: CreateCluster::ID,
            target: Some((project, zone)),
            ..Self::default()
        }
    }

    /// Bind exactly one operation to an independent, checked cluster read.
    /// Its project, zone and resource IDs are checked against the new request.
    pub fn for_cluster<O: Operation>(cluster: &'a ControlResponse<GetCluster>) -> Self {
        Self {
            operation: O::ID,
            cluster: Some(cluster),
            ..Self::default()
        }
    }

    /// Supply the catalog page containing the requested engine version or
    /// the current version's settings. Use a page filtered to eligible versions.
    pub const fn versions(mut self, page: &'a ControlResponse<ListClusterVersions>) -> Self {
        self.versions = Some(page);
        self
    }

    /// Supply the catalog page containing the requested node type.
    pub const fn nodes(mut self, page: &'a ControlResponse<ListNodeTypes>) -> Self {
        self.nodes = Some(page);
        self
    }

    /// For an upgrade only, supply a separate page when the current node
    /// type is not on the target page.
    pub const fn previous_nodes(mut self, page: &'a ControlResponse<ListNodeTypes>) -> Self {
        self.previous_nodes = Some(page);
        self
    }

    /// Acknowledge only the effects of the prepared operation.
    pub const fn effects(mut self, effects: &'a [RedisEffect]) -> Self {
        self.effects = effects;
        self
    }

    pub(super) fn require(&self, effect: RedisEffect) -> Result<()> {
        self.effects
            .contains(&effect)
            .then_some(())
            .ok_or(ContractError::Intent)
    }

    pub(super) fn current(&self) -> Result<View<'a, Cluster>> {
        self.cluster.ok_or(ContractError::Intent)?.data()
    }
}

pub(super) fn checked<'a>(intent: Intent<'a>, spec: &Spec) -> Result<&'a RedisReview<'a>> {
    let Approval::Redis(review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    if review.operation != spec.key || review.effects.len() > 16 {
        return Err(ContractError::Intent);
    }
    Ok(review)
}
