//! Evidence remains borrowed across dispatch and response validation.
use super::*;

/// Consequence of a reviewed RDB operation. This is separate from cost,
/// destructive approval, permit lifetime and the remote-state decision.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RdbChange {
    /// Create an instance, database or replica.
    Provision,
    /// Clone a database instance or create a new one from a snapshot.
    Duplicate,
    /// Create a logical backup or snapshot.
    Capture,
    /// Export a logical backup or prepare daily log archives.
    Export,
    /// Restore into the reviewed destination, including stored permissions.
    Restore,
    /// Change metadata or retention on an instance, backup or snapshot.
    Configure,
    /// Append ACL rules or engine settings.
    Append,
    /// Replace ACL rules or mutable settings.
    Replace,
    /// Replace an ACL with an explicitly empty list.
    Clear,
    /// Delete selected ACL rules or settings.
    Remove,
    /// Add a database user or rotate the password of an existing one.
    Credentials,
    /// Grant database permissions or administrator status.
    Grant,
    /// Revoke permissions, administrator status or a user.
    Revoke,
    /// Add endpoints.
    Attach,
    /// Move an existing endpoint.
    Migrate,
    /// Delete an endpoint.
    Detach,
    /// Permanently remove a database, instance, replica, snapshot or backup.
    Delete,
    /// Purge one named log.
    Purge,
    /// Renew the certificate, invalidating prior trust configuration.
    Renew,
    /// Apply a scheduled maintenance within the approved window.
    Maintenance,
    /// Restart the instance.
    Restart,
    /// Upgrade one component, possibly interrupting service.
    Upgrade,
    /// Promote a read replica to an instance.
    Promote,
    /// Reset and resynchronize a replica.
    Reset,
}

/// Independent observations; never inferred from an arbitrary response.
/// Supply current facts from the same authorized account and region.
#[derive(Default, Clone, Copy)]
pub enum RdbEvidence<'a> {
    /// No extra resource snapshot for this operation.
    #[default]
    None,
    /// Backup ID, source instance and source database, in that order.
    Backup(ResourceId<'a>, ResourceId<'a>, &'a str),
    /// Restore a known backup into a separately authorized target.
    Restore {
        /// Backup to restore.
        backup: ResourceId<'a>,
        /// Instance that produced the backup.
        source: ResourceId<'a>,
        /// Database captured in the backup.
        database: &'a str,
        /// Instance whose data may change.
        destination: ResourceId<'a>,
        /// Database whose data and permissions may change.
        target: &'a str,
    },
    /// Snapshot and original instance.
    Snapshot(ResourceId<'a>, ResourceId<'a>),
    /// Reviewed database on this instance; managed databases cannot be dropped.
    Database {
        /// Owning instance.
        instance: ResourceId<'a>,
        /// Exact database name.
        name: &'a str,
        /// Whether the database is service-managed.
        managed: bool,
    },
    /// Reviewed account and administrator change safety.
    User {
        /// Owning instance.
        instance: ResourceId<'a>,
        /// Exact user name.
        name: &'a str,
        /// Current administrator bit.
        admin: bool,
        /// Another independently verified administrator remains.
        other_admin: bool,
    },
    /// Owning instance and the current count of its replicas.
    ReplicaCount(ResourceId<'a>, u8),
    /// Observed replica topology. Both endpoint slots are significant.
    Replica {
        /// Read replica.
        replica: ResourceId<'a>,
        /// Primary instance.
        primary: ResourceId<'a>,
        /// Current direct-access endpoint, if any.
        public: Option<ResourceId<'a>>,
        /// Current Private Network endpoint, if any.
        private: Option<ResourceId<'a>>,
    },
    /// Independently checked endpoint and owner for deletion or migration.
    Endpoint {
        /// Existing endpoint.
        endpoint: ResourceId<'a>,
        /// Original owning instance.
        source: ResourceId<'a>,
        /// Approved new owner, absent for deletion.
        destination: Option<ResourceId<'a>>,
    },
    /// Instance and reviewed mutable setting names, excluding init-only names.
    Settings(ResourceId<'a>, &'a [&'a str]),
    /// Applicable maintenance event and fresh trusted current time.
    Maintenance {
        /// Affected instance.
        instance: ResourceId<'a>,
        /// Opening of the approved window.
        start: Timestamp,
        /// End of the window, exclusive.
        stop: Timestamp,
        /// Trusted time at review.
        now: Timestamp,
    },
    /// Current instance and independently observed upgrade candidate.
    Version(ResourceId<'a>, ResourceId<'a>),
    /// Current disk and selected offer limits, in bytes.
    Volume {
        /// Affected instance.
        instance: ResourceId<'a>,
        /// Current disk size.
        current: u64,
        /// Maximum permitted size.
        maximum: u64,
        /// Allowed positive size increment.
        chunk: u64,
    },
}

/// A borrowed, exact RDB review. The default does not authorize anything.
#[derive(Default, Clone, Copy)]
#[must_use]
pub struct RdbReview<'a> {
    binding: Option<(AccountScope<'a>, Region, RdbChange)>,
    operation: &'static str,
    fields: &'a [Assigned<'a>],
    pub(super) evidence: RdbEvidence<'a>,
    pub(super) network: bool,
    pub(super) all_sources: bool,
    pub(super) privileges: bool,
    pub(super) interruption: bool,
    pub(super) retention: Option<(Timestamp, Option<Timestamp>)>,
}

impl<'a> RdbReview<'a> {
    /// Bind an independently approved record. All fields must match, even
    /// optional assignments, PATCH nulls, query flags and nested array order.
    /// Passwords must borrow the very same protected storage.
    pub fn new<O: Operation>(
        account: AccountScope<'a>,
        region: Region,
        change: RdbChange,
        expected: &'a Record<'a, O>,
    ) -> Self {
        Self {
            binding: Some((account, region, change)),
            operation: O::ID,
            fields: &expected.values,
            ..Self::default()
        }
    }

    /// Replace the previous independent resource evidence.
    pub const fn evidence(mut self, evidence: RdbEvidence<'a>) -> Self {
        self.evidence = evidence;
        self
    }

    /// Accept exposure, migration or loss of the reviewed network access.
    pub const fn network_change(mut self) -> Self {
        self.network = true;
        self
    }

    /// Additionally accept an ACL allowing an entire IP address family.
    pub const fn all_sources(mut self) -> Self {
        self.all_sources = true;
        self
    }

    /// Accept the reviewed privilege change or restoration of saved permissions.
    pub const fn privileges(mut self) -> Self {
        self.privileges = true;
        self
    }

    /// Accept the reviewed availability impact and required client updates.
    pub const fn interruption(mut self) -> Self {
        self.interruption = true;
        self
    }

    /// Review data loss and retention. `now` is trusted review time. An active
    /// `keep_until` forbids erasure or retention shortening below the hold.
    /// Pass `None` only after independently establishing there is no hold.
    pub const fn retention(mut self, now: Timestamp, keep_until: Option<Timestamp>) -> Self {
        self.retention = Some((now, keep_until));
        self
    }

    pub(super) fn verify(&self, s: Subject<'_>, spec: &Spec, change: RdbChange) -> Result<()> {
        if self.binding != Some((s.account(), region(s)?, change))
            || self.operation != spec.key
            || !same_fields(s.fields, self.fields)
        {
            return Err(ContractError::Intent);
        }
        Ok(())
    }
}

impl<'a> Intent<'a> {
    /// Replace all earlier product approvals with a single RDB decision.
    pub const fn review_rdb(mut self, review: &'a RdbReview<'a>) -> Self {
        self.approval = Approval::Rdb(review);
        self
    }
}

fn same_fields(actual: &[Assigned<'_>], expected: &[Assigned<'_>]) -> bool {
    actual.len() == expected.len()
        && actual.iter().all(|field| {
            input::find(expected, field.field.location, field.field.name)
                .is_some_and(|part| same_part(field.field.name, &field.part, part))
        })
}

// Record construction already rejects duplicate assignments. Only the RDB
// input kinds are comparable; new kinds require their own explicit decision.
fn same_part(name: &str, a: &Part<'_>, b: &Part<'_>) -> bool {
    match (a, b) {
        (Part::Text(x), Part::Text(y)) if name == "password" => core::ptr::eq(*x, *y),
        (Part::Text(x), Part::Text(y)) => x == y,
        (Part::Unsigned(x), Part::Unsigned(y)) => x == y,
        (Part::Bool(x), Part::Bool(y)) => x == y,
        (Part::Null, Part::Null) => true,
        (Part::Object(x), Part::Object(y)) => same_fields(x, y),
        (Part::Array(x), Part::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(v, w)| same_part(name, v, w))
        }
        _ => false,
    }
}
