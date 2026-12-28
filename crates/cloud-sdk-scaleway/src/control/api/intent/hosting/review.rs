use super::*;

/// A deliberately selected DNS scope. The two wire encodings are alternatives.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HostingDns {
    /// Do not request DNS changes.
    Manual,
    /// Update the specified subsets, never the entire zone.
    Selected {
        /// Change nameservers.
        nameservers: bool,
        /// Update web records.
        web: bool,
        /// Update mail records.
        mail: bool,
    },
    /// Approve replacement of all records.
    All,
}

/// Approved option and quota, based on the selected offer and actual usage.
#[derive(Clone, Copy)]
pub struct HostingQuantity<'a> {
    /// Option UUID.
    pub id: &'a str,
    /// Exact quantity, not a delta.
    pub quantity: u32,
    /// Current use, including stored data, in the same units.
    pub used: u32,
}

/// One reviewed term, including its commercial basis and price ceiling.
#[derive(Clone, Copy)]
pub struct HostingTerm<'a> {
    /// Commitment identifier.
    pub id: &'a str,
    /// Reviewed duration in months.
    pub months: u32,
    /// Billing mode, e.g. `purchase_order`.
    pub billing_mode: &'a str,
    /// Maximum quoted term price in billionths of the selected currency.
    pub max_nanos: u128,
}

/// Independently checked regional offer and commercial limits. Not a permit.
#[derive(Clone, Copy)]
pub struct HostingOffer<'a> {
    /// Binding of the catalog query. None for a new plan.
    pub hosting: Option<&'a str>,
    /// Fresh ListOffers entry. For upgrades list offers for the exact hosting.
    pub catalog: &'a View<'a, offers::Offer>,
    /// Independently selected offer UUID.
    pub id: &'a str,
    /// Selected control panel.
    pub panel: &'a str,
    /// Currency of the quote and any subsequent terms.
    pub currency: &'a str,
    /// Maximum base plus selected options in billionths, before commitment pricing.
    pub max_nanos: u128,
    /// Exact options, in wire order. Review every applicable quota.
    pub options: &'a [HostingQuantity<'a>],
    /// Initial commitment followed by every known renewal. Empty for no commitment.
    pub terms: &'a [HostingTerm<'a>],
}

/// Initial order. Ownership and DNS validation must already be established.
#[derive(Clone, Copy)]
pub struct HostingOrder<'a> {
    /// Reviewed quote and capacity.
    pub offer: &'a HostingOffer<'a>,
    /// Contact authorized to receive management information.
    pub email: &'a str,
    /// Send the welcome message. Omission on the wire means send.
    pub welcome: bool,
    /// Validated custom domain, if any.
    pub domain: Option<&'a str>,
    /// Free subdomain prefix, if any.
    pub subdomain: Option<&'a str>,
    /// Explicit DNS side effects.
    pub dns: HostingDns,
    /// Exact initial tags.
    pub tags: &'a [&'a str],
}

/// A reviewed PATCH. `None` preserves a field; empty tags clear all tags.
#[derive(Default, Clone, Copy)]
pub struct HostingUpdate<'a> {
    /// New email recipient.
    pub email: Option<&'a str>,
    /// Replacement tags.
    pub tags: Option<&'a [&'a str]>,
    /// Offer or option change.
    pub offer: Option<&'a HostingOffer<'a>>,
    /// New protection state.
    pub protected: Option<bool>,
    /// Exact current commitment ID and whether to terminate at expiry.
    pub terminate: Option<(&'a str, bool)>,
}

/// The inventory and maximum restore volume checked for one backup.
#[derive(Clone, Copy)]
pub struct HostingRestore<'a> {
    /// Independently verified owning hosting UUID.
    pub hosting: &'a str,
    /// Independently confirmed backup identifier.
    pub id: &'a str,
    /// Fresh GetBackup result from this hosting.
    pub snapshot: &'a View<'a, backups::Backup>,
    /// Maximum bytes authorized for restoration.
    pub max_bytes: u64,
    /// `None` means full restore. Otherwise exact IDs and their complete inventory.
    pub items: Option<(
        &'a [&'a str],
        &'a View<'a, backups::ListBackupItemsResponse>,
    )>,
}

/// Exact operation-specific approval. No variant grants network access.
#[derive(Default, Clone, Copy)]
#[non_exhaustive]
pub enum HostingChange<'a> {
    /// Inventory without a separate child identifier.
    #[default]
    Observe,
    /// Order a plan.
    Order(&'a HostingOrder<'a>),
    /// Change pricing, protection or metadata.
    Update(&'a HostingUpdate<'a>),
    /// Schedule deletion of this confirmed primary domain's entire hosting.
    Delete(&'a str),
    /// Wipe and re-provision this confirmed domain's hosting.
    Reset(&'a str),
    /// Reset the selected main user's credentials.
    ResetPassword,
    /// Issue a one-time session bound to the exact trusted HTTPS dashboard origin.
    Session(&'a str),
    /// Move to another panel or server, even when the panel name stays the same.
    Migrate(&'a HostingOffer<'a>),
    /// Attach an independently verified custom domain.
    Attach(&'a str),
    /// Detach the observed custom domain.
    Detach(&'a str),
    /// Replace the free domain after confirming its availability.
    FreeDomain(&'a str),
    /// Destroy these domains including dependent mail, FTP and DNS resources.
    DeleteDomains(&'a [&'a str]),
    /// Inspect one backup or its inventory.
    Backup(&'a str),
    /// Inspect one restore operation.
    Progress(&'a str),
    /// Overwrite data after independent backup and storage checks.
    Restore(&'a HostingRestore<'a>),
    /// A hosting sub-API decision, separate from plan lifecycle approval.
    Service(HostingService<'a>),
}

/// Caller evidence for a single operation. Default denies every request.
#[derive(Default, Clone, Copy)]
#[must_use]
pub struct HostingReview<'a> {
    pub(super) operation: &'static str,
    pub(super) account: Option<AccountScope<'a>>,
    pub(super) region: Option<Region>,
    pub(super) id: Option<&'a str>,
    pub(super) current: Option<&'a View<'a, api::Hosting>>,
    pub(super) user: Option<&'a str>,
    pub(super) change: HostingChange<'a>,
}

impl<'a> HostingReview<'a> {
    /// Select the operation and exact scope. Use `None` when no hosting is targeted.
    pub fn for_operation<O: Operation>(
        account: AccountScope<'a>,
        region: Region,
        id: Option<&'a str>,
    ) -> Self {
        Self {
            operation: O::ID,
            account: Some(account),
            region: Some(region),
            id,
            ..Self::default()
        }
    }

    /// Bind an existing plan and its independently verified main user.
    pub const fn current(mut self, plan: &'a View<'a, api::Hosting>, user: &'a str) -> Self {
        self.current = Some(plan);
        self.user = Some(user);
        self
    }

    /// Authorize exactly one change in the selected scope.
    pub const fn change(mut self, change: HostingChange<'a>) -> Self {
        self.change = change;
        self
    }

    /// Replace the previous plan or sub-API decision.
    pub const fn service(self, selection: HostingService<'a>) -> Self {
        self.change(HostingChange::Service(selection))
    }
}

impl<'a> Intent<'a> {
    /// Replace any previous product approval with the supplied hosting review.
    pub const fn hosting(mut self, review: &'a HostingReview<'a>) -> Self {
        self.approval = Approval::Hosting(review);
        self
    }
}
