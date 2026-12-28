use super::*;
use core::net::Ipv4Addr;

/// The physical capacity independently observed for one partitioned disk.
#[derive(Clone, Copy)]
pub struct MetalDisk<'a> {
    /// Exact device name (for example `/dev/sda`).
    pub device: &'a str,
    /// Maximum usable partition bytes after reserving disk metadata.
    pub bytes: u64,
}

/// Permission to install the specified OS, including disk erasure.
/// Confirm that OS requirements and the selected offer have been checked.
#[derive(Clone, Copy)]
pub struct MetalInstall<'a> {
    /// Exact OS UUID.
    pub os_id: &'a str,
    /// Exact hostname of the installation.
    pub hostname: &'a str,
    /// Nonempty ordered selection of previously checked SSH key IDs.
    pub ssh_keys: &'a [&'a str],
    /// For a custom layout, every disk and its usable size. Empty for default layout.
    pub disks: &'a [MetalDisk<'a>],
    /// Permit supplying protected installation or service credentials.
    pub credentials: bool,
    /// Permit the exact cloud-init input inspected before authorization.
    pub user_data: bool,
    /// Independently reviewed HTTPS network boot URL and persistence.
    pub network_boot: Option<(&'a str, bool)>,
}

/// One reviewed order, not a quote, quota lookup, or reservation.
#[derive(Clone, Copy)]
pub struct MetalOrder<'a> {
    /// Exact offer UUID, verified available in the selected zone.
    pub offer_id: &'a str,
    /// Reviewed name in the common or individual server request.
    pub name: &'a str,
    /// Empty for a single order. Otherwise the ordered batch hostnames.
    pub batch: &'a [&'a str],
    /// Remaining capacity in the project for this offer, including quota.
    pub available: u32,
    /// Options and fees independently reviewed, in request order.
    pub options: &'a [&'a str],
    /// Exact subscription commitment; `None` requires omission.
    pub period: Option<&'a str>,
    /// Deletion protection on creation.
    pub protected: bool,
    /// Initial install, including disk or boot changes.
    pub installation: Option<&'a MetalInstall<'a>>,
    /// Authorize passing the exact privately inspected user data.
    pub user_data: bool,
}

/// Stable power observation before a lifecycle change. Do not construct
/// this from transitional, absent or unrecognized provider states.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MetalPower {
    /// Server is ready.
    Ready,
    /// Server is stopped but still allocated.
    Stopped,
    /// Server is in a known error state.
    Error,
}

/// Independently observed lifecycle and protection state.
#[derive(Clone, Copy)]
pub struct MetalState {
    /// Last checked power state.
    pub power: MetalPower,
    /// Current deletion protection.
    pub protected: bool,
    /// A pending cancellation or deletion must be reconciled first.
    pub scheduled_deletion: bool,
}

/// Boot mode and exact extra SSH key selection.
#[derive(Clone, Copy)]
pub enum MetalBoot<'a> {
    /// Use the provider's default; requires omitted type and no added keys.
    Default,
    /// Explicit normal boot.
    Normal,
    /// Explicit rescue boot. Review any extra keys before enabling access.
    Rescue(&'a [&'a str]),
}

/// One reviewed operation, in addition to the signed-off wire plan.
#[derive(Default, Clone, Copy)]
#[non_exhaustive]
pub enum MetalChange<'a> {
    /// Metadata only. Sensitive output still requires `Intent::sensitive`.
    #[default]
    Observe,
    /// Dedicated networking, separate from the server lifecycle.
    Network(MetalNetwork<'a>),
    /// Order one or more physical servers.
    Order(&'a MetalOrder<'a>),
    /// Destructive operating system installation.
    Install(&'a MetalInstall<'a>),
    /// Validate a layout for the exact offer and OS; grants no install permission.
    ValidateLayout {
        /// Selected offer.
        offer_id: &'a str,
        /// Selected operating system.
        os_id: &'a str,
        /// Independently reviewed devices and usable sizes.
        disks: &'a [MetalDisk<'a>],
    },
    /// Edit server properties. Empty or all-null patches are not changes.
    Update {
        /// Exact new protection flag, if changing it.
        protection: Option<bool>,
        /// Explicitly cancel a scheduled deletion.
        cancel_deletion: bool,
        /// Explicitly authorize the supplied cloud-init data.
        user_data: bool,
    },
    /// Delete an unprotected server and lose its local storage.
    Delete,
    /// Start or reboot as selected by the operation.
    Boot(MetalBoot<'a>),
    /// Stop without release; billing can continue.
    Stop,
    /// Subscribe to a reviewed option and fee.
    AddOption {
        /// Trusted time at review.
        now: Timestamp,
        /// Exact future expiry or no expiry.
        expires_at: Option<Timestamp>,
    },
    /// Remove an existing paid option, including its service effects.
    RemoveOption,
    /// Switch the independently verified hourly server to monthly billing.
    MigrateMonthly,
    /// Change commitment renewal.
    AutoRenew(bool),
    /// Start or extend a commitment for the exact named period.
    Commit(&'a str),
    /// Open remote console access after installation and option activation.
    OpenConsole {
        /// Single independently reviewed IPv4 source address.
        source: Ipv4Addr,
        /// Installation completion time.
        installed: Timestamp,
        /// Trusted current time.
        now: Timestamp,
        /// The billable Remote Access option was independently checked.
        option_active: bool,
    },
    /// Close remote console access. Does not remove its paid option.
    CloseConsole,
    /// Change the exact selected project setting.
    Setting(bool),
}

/// Borrowed evidence. The default grants no authority. The operation includes
/// the exact product, version, interface and method supplied by the catalog.
#[derive(Clone, Copy, Default)]
#[must_use]
pub struct MetalReview<'a> {
    pub(super) operation: &'static str,
    pub(super) account: Option<AccountScope<'a>>,
    pub(super) zone: Option<Zone>,
    pub(super) path: &'a [&'a str],
    pub(super) change: MetalChange<'a>,
    pub(super) state: Option<MetalState>,
}

impl<'a> MetalReview<'a> {
    /// Bind independent identifiers in URL order (without the zone).
    pub fn for_operation<O: Operation>(
        account: AccountScope<'a>,
        zone: Zone,
        path: &'a [&'a str],
    ) -> Self {
        Self {
            operation: O::ID,
            account: Some(account),
            zone: Some(zone),
            path,
            ..Self::default()
        }
    }

    /// Replace the selected product action.
    pub const fn change(mut self, change: MetalChange<'a>) -> Self {
        self.change = change;
        self
    }

    /// Supply fresh state of the independently selected server.
    pub const fn state(mut self, state: MetalState) -> Self {
        self.state = Some(state);
        self
    }
}

impl<'a> Intent<'a> {
    /// Select only this Elastic Metal review. Any other product decision is discarded.
    pub const fn metal(mut self, review: &'a MetalReview<'a>) -> Self {
        self.approval = Approval::Metal(review);
        self
    }
}
