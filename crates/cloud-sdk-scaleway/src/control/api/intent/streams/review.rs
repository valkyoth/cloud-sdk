use super::*;

/// A decision for one independently verified control operation. No passwords,
/// NATS credential contents or CA bytes belong in a review.
#[derive(Clone, Copy, Default)]
pub enum StreamAction<'a> {
    /// Project-filtered Kafka cluster or NATS account inventory.
    #[default]
    Inventory,
    /// Known Kafka parent for inspection of users or CA material, or GetCluster.
    KafkaCluster(ResourceId<'a>),
    /// Confirm the quoted cluster, login name, network membership and cost.
    CreateKafka {
        /// Approved cluster name.
        name: &'a str,
        /// Initial login, not a control-plane identity.
        user: &'a str,
        /// Reviewed provisioning plan.
        plan: &'a KafkaPlan<'a>,
    },
    /// Approve the post-change configuration of a ready cluster, after
    /// checking upgrade compatibility, availability and interruption risk.
    ChangeKafka {
        /// Existing cluster.
        cluster: ResourceId<'a>,
        /// Fresh checked observation, including the previous disk size,
        /// version, broker placement, readiness and network membership.
        observed: &'a View<'a, k::Cluster>,
        /// Intended state, including the unchanged placement and networks.
        plan: &'a KafkaPlan<'a>,
    },
    /// Accept destruction of this cluster, endpoints and retained messages.
    DestroyKafka(ResourceId<'a>),
    /// Confirm coordinated password rotation for the single existing user.
    RotatePassword {
        /// Verified cluster.
        cluster: ResourceId<'a>,
        /// Exact immutable username.
        username: &'a str,
    },
    /// Accept invalidating prior trust and arrange CA redistribution.
    RenewAuthority(ResourceId<'a>),
    /// Confirm network ownership, non-duplication, connectivity and price.
    Attach {
        /// Target cluster.
        cluster: ResourceId<'a>,
        /// Approved private network.
        network: ResourceId<'a>,
    },
    /// Verify the endpoint belongs to this cluster and check for loss of access.
    Detach {
        /// Independently checked cluster, not present in the path.
        cluster: ResourceId<'a>,
        /// Exact attachment to remove.
        endpoint: ResourceId<'a>,
        /// Checked ready cluster and its full endpoint inventory.
        observed: &'a View<'a, k::Cluster>,
        /// Acknowledge disconnection only when removing the final endpoint.
        disconnect: bool,
    },
    /// Confirm the account name and expected storage and retained-message costs.
    CreateNats {
        /// Approved new namespace.
        name: &'a str,
        /// Separate cost estimate, never serialized as account settings.
        storage: NatsStorage<'a>,
    },
    /// Get this account or list its credential metadata.
    NatsAccount(ResourceId<'a>),
    /// Change the display name without changing the namespace.
    RenameNats {
        /// Account identifier.
        account: ResourceId<'a>,
        /// Approved new name.
        name: &'a str,
    },
    /// Accept destroying retained data and revoking all access in this account.
    DestroyNats(ResourceId<'a>),
    /// Grant publish, receive and management rights, not a granular ACL.
    GrantFullAccess {
        /// Verified namespace.
        account: ResourceId<'a>,
        /// Approved credential label.
        name: &'a str,
    },
    /// Inspect metadata for this credential, not its secret.
    NatsCredential {
        /// Independently checked namespace.
        account: ResourceId<'a>,
        /// Exact credential identifier.
        credential: ResourceId<'a>,
    },
    /// Revoke after checking all dependent clients and any replacement.
    Revoke {
        /// Verified namespace of both old and replacement credentials.
        account: ResourceId<'a>,
        /// Exact credential to retire.
        credential: ResourceId<'a>,
        /// Checked metadata of the exact retiring credential.
        observed: &'a View<'a, n::NatsCredentials>,
        /// Checked metadata for a distinct, working replacement, or
        /// explicitly revoke without one. Never pass an issuance response.
        replacement: Option<&'a View<'a, n::NatsCredentials>>,
    },
}

/// Additional operation-, account- and region-specific authority checks.
/// An empty review authorizes nothing. Execution still requires a separate
/// cost, side-effect and remote-state decision.
#[derive(Clone, Copy, Default)]
#[must_use]
pub struct StreamReview<'a> {
    operation: &'static str,
    account: Option<AccountScope<'a>>,
    region: Option<Region>,
    action: StreamAction<'a>,
}

impl<'a> StreamReview<'a> {
    /// Bind one decision to the exact operation and trusted destination.
    pub fn new<O: Operation>(
        account: AccountScope<'a>,
        region: Region,
        action: StreamAction<'a>,
    ) -> Self {
        Self {
            operation: O::ID,
            account: Some(account),
            region: Some(region),
            action,
        }
    }

    pub(super) fn check(self, s: Subject<'_>, spec: &Spec) -> Result<StreamAction<'a>> {
        if spec.key != self.operation {
            return Err(ContractError::Intent);
        }
        if self.account != Some(s.account())
            || self.region != Some(region(s)?)
            || s.account().project().is_none()
        {
            return Err(ContractError::Scope);
        }
        Ok(self.action)
    }
}

impl<'a> Intent<'a> {
    /// Select only this Kafka or NATS review, replacing any product approval.
    pub const fn streams(mut self, review: &'a StreamReview<'a>) -> Self {
        self.approval = Approval::Streams(review);
        self
    }
}
