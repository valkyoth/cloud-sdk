use super::*;

/// The independently reviewed effect, not IAM or a C13 delivery permit.
///
/// Check fresh ownership, recovery paths, access continuity, cost, applicable
/// quotas and in-flight work before selecting a variant. Reconcile any earlier
/// uncertain attempt first. Never reuse observations across operations.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum MongoDbChange<'a> {
    /// Provision a new database and its initial all-databases administrator.
    CreateInstance {
        /// Includes public exposure (also required for generated endpoints).
        public: bool,
    },
    /// Approve new labels and, separately, any snapshot-policy change.
    UpdateInstance {
        /// Confirm retention, scheduling cost and any loss of coverage.
        schedule: bool,
    },
    /// Approve the irreversible increase or advertised engine upgrade.
    UpgradeInstance,
    /// Destroy the database after checking recoverability and dependencies.
    DeleteInstance,
    /// Add the exact network attachment, including its access policy.
    CreateEndpoint {
        /// Public rather than a verified same-project private network.
        public: bool,
    },
    /// Disconnect a known endpoint after updating dependent clients.
    DeleteEndpoint {
        /// Explicitly approve disconnecting the last endpoint.
        last: bool,
    },
    /// Create a new user without unreviewed grants.
    CreateUser,
    /// Rotate the exact user's password after reviewing current access.
    UpdateUser,
    /// Delete this user with a verified alternative administration path.
    DeleteUser,
    /// Replace the entire grant set, having verified continuing admin access.
    ReplaceRoles {
        /// Approve writes, administration, sync or any-database scope.
        elevated: bool,
        /// Confirm removal of all roles, not an omitted assignment.
        revoke_all: bool,
    },
    /// Create a billable backup after checking concurrent operations.
    CreateSnapshot {
        /// Trusted current UTC time for expiry checks.
        now: Timestamp,
    },
    /// Rename or change retention, including shortening it.
    UpdateSnapshot {
        /// Trusted current UTC time for expiry checks.
        now: Timestamp,
    },
    /// Remove a verified backup after an independent retention check.
    DeleteSnapshot,
    /// Create a distinct instance with restored data, users and possible
    /// public exposure. No restore may already be pending on the source.
    Restore {
        /// Trusted current UTC time for expiry checks.
        now: Timestamp,
        /// Fresh complete project/region inventory of (name, ID) pairs.
        /// Use None only for reserved names with no assigned instance yet.
        occupied: &'a [(&'a str, Option<ResourceId<'a>>)],
    },
    /// Trigger the checked planned maintenance, accepting disruption.
    ApplyMaintenance(&'a ControlResponse<v1::GetMaintenance>),
}

#[derive(Clone, Copy)]
pub(super) enum Source<'a> {
    Stable(&'a ControlResponse<v1::GetInstance>),
    Alpha(&'a ControlResponse<alpha::GetInstance>),
}

#[derive(Clone, Copy)]
pub(super) enum Backup<'a> {
    Stable(&'a ControlResponse<v1::GetSnapshot>),
    Alpha(&'a ControlResponse<alpha::GetSnapshot>),
}

#[derive(Clone, Copy)]
pub(super) enum Offers<'a> {
    Stable(&'a ControlResponse<v1::ListNodeTypes>),
    Alpha(&'a ControlResponse<alpha::ListNodeTypes>),
}

#[derive(Clone, Copy)]
pub(super) enum Versions<'a> {
    Stable(&'a ControlResponse<v1::ListVersions>, Timestamp),
    Alpha(&'a ControlResponse<alpha::ListVersions>, Timestamp),
}

#[derive(Clone, Copy)]
pub(super) enum Users<'a> {
    Stable(&'a ControlResponse<v1::ListUsers>),
    Alpha(&'a ControlResponse<alpha::ListUsers>),
}

/// Caller attestations for a single typed MongoDB control-plane request.
/// The default is inert. All data is borrowed; the review grants no transport
/// authority and does not replace checking IAM, freshness or concurrent work.
#[derive(Default, Clone, Copy)]
#[must_use]
pub struct MongoDbReview<'a> {
    binding: Option<(&'static str, AccountScope<'a>, Locality)>,
    fields: &'a [Assigned<'a>],
    pub(super) source: Option<Source<'a>>,
    pub(super) backup: Option<Backup<'a>>,
    pub(super) offers: Option<Offers<'a>>,
    pub(super) versions: Option<Versions<'a>>,
    pub(super) users: Option<Users<'a>>,
    pub(super) inventory: Option<&'a [ResourceId<'a>]>,
    pub(super) effect: Option<MongoDbChange<'a>>,
}

impl<'a> MongoDbReview<'a> {
    /// Confirm the exact approved request (including nested payload and
    /// borrowed password storage) and independently verified ownership.
    pub fn for_request<O: Operation>(
        account: AccountScope<'a>,
        region: Region,
        record: &'a Record<'a, O>,
    ) -> Self {
        Self {
            binding: Some((O::ID, account, Locality::Regional(region))),
            fields: &record.values,
            ..Self::default()
        }
    }

    /// Bind a checked v1 parent instance. For a retained snapshot of a
    /// deleted instance, independently verify this historical provenance.
    pub const fn instance(mut self, parent: &'a ControlResponse<v1::GetInstance>) -> Self {
        self.users = None;
        self.source = Some(Source::Stable(parent));
        self.inventory = None;
        self.backup = None;
        self
    }

    /// Bind a checked v1alpha1 parent, with the same provenance requirement.
    pub const fn alpha_instance(mut self, parent: &'a ControlResponse<alpha::GetInstance>) -> Self {
        self.users = None;
        self.source = Some(Source::Alpha(parent));
        self.inventory = None;
        self.backup = None;
        self
    }

    /// For project-wide ListSnapshots only, attest to the complete set of
    /// permitted source instance UUIDs, including verified historical ones.
    pub const fn snapshot_inventory(mut self, instances: &'a [ResourceId<'a>]) -> Self {
        self.users = None;
        self.inventory = Some(instances);
        self.source = None;
        self.backup = None;
        self
    }

    /// Bind a checked v1 backup after binding its source instance.
    pub const fn snapshot(mut self, backup: &'a ControlResponse<v1::GetSnapshot>) -> Self {
        self.backup = Some(Backup::Stable(backup));
        self
    }

    /// Attest that this fresh v1 page came from the bound parent instance.
    /// The provider does not include that identity in user replies.
    pub const fn users(mut self, users: &'a ControlResponse<v1::ListUsers>) -> Self {
        self.users = Some(Users::Stable(users));
        self
    }

    /// Attest to the corresponding v1alpha1 user page after binding the parent.
    pub const fn alpha_users(mut self, users: &'a ControlResponse<alpha::ListUsers>) -> Self {
        self.users = Some(Users::Alpha(users));
        self
    }

    /// Bind a checked v1alpha1 backup after binding its source instance.
    pub const fn alpha_snapshot(mut self, backup: &'a ControlResponse<alpha::GetSnapshot>) -> Self {
        self.backup = Some(Backup::Alpha(backup));
        self
    }

    /// Replace any previous change decision for this exact record.
    pub const fn change(mut self, effect: MongoDbChange<'a>) -> Self {
        self.effect = Some(effect);
        self
    }

    /// Bind the current v1 catalog page for this same project and region,
    /// after reviewing the selected offer, including any beta conditions.
    pub const fn nodes(mut self, nodes: &'a ControlResponse<v1::ListNodeTypes>) -> Self {
        self.offers = Some(Offers::Stable(nodes));
        self
    }

    /// Bind the corresponding v1alpha1 catalog, not the current v1 offers.
    pub const fn alpha_nodes(mut self, nodes: &'a ControlResponse<alpha::ListNodeTypes>) -> Self {
        self.offers = Some(Offers::Alpha(nodes));
        self
    }

    /// Confirm the fresh v1 engine listing and trusted current UTC time
    /// for provisioning or engine upgrade. Check support for omitted dates.
    pub const fn versions(
        mut self,
        page: &'a ControlResponse<v1::ListVersions>,
        now: Timestamp,
    ) -> Self {
        self.versions = Some(Versions::Stable(page, now));
        self
    }

    /// Bind an alpha version listing and trusted current UTC time for creation.
    pub const fn alpha_versions(
        mut self,
        page: &'a ControlResponse<alpha::ListVersions>,
        now: Timestamp,
    ) -> Self {
        self.versions = Some(Versions::Alpha(page, now));
        self
    }
}

impl<'a> Intent<'a> {
    /// Replace any previous product approval. Sensitive handling and C13
    /// confirmation are separate decisions.
    pub const fn mongodb(mut self, review: &'a MongoDbReview<'a>) -> Self {
        self.approval = Approval::MongoDb(review);
        self
    }
}

pub(super) fn approval(intent: Intent<'_>) -> Result<&MongoDbReview<'_>> {
    let Approval::MongoDb(review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    Ok(review)
}

pub(super) fn bound<'a>(
    s: Subject<'a>,
    spec: &Spec,
    intent: Intent<'a>,
) -> Result<&'a MongoDbReview<'a>> {
    let review = approval(intent)?;
    if review.binding != Some((spec.key, s.account(), s.destination.locality()))
        || !same_fields(s.fields, review.fields)
        || review.effect.is_some() != spec.precondition
    {
        return Err(ContractError::Intent);
    }
    Ok(review)
}

fn same_fields(actual: &[Assigned<'_>], expected: &[Assigned<'_>]) -> bool {
    actual.len() == expected.len()
        && actual.iter().all(|pair| {
            let Some(part) = input::find(expected, pair.field.location, pair.field.name) else {
                return false;
            };
            if pair.field.name == "password" {
                // Compare storage identity, never secret contents.
                matches!((&pair.part, part), (Part::Text(x), Part::Text(y)) if core::ptr::eq(*x,*y))
            } else {
                same(&pair.part, part)
            }
        })
}

fn same(a: &Part<'_>, b: &Part<'_>) -> bool {
    match (a, b) {
        (Part::Text(x), Part::Text(y)) => x == y,
        (Part::Unsigned(x), Part::Unsigned(y)) => x == y,
        (Part::Signed(x), Part::Signed(y)) => x == y,
        (Part::Bool(x), Part::Bool(y)) => x == y,
        (Part::Object(x), Part::Object(y)) => same_fields(x, y),
        (Part::Array(x), Part::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b))
        }
        _ => false,
    }
}
