use super::*;

/// One reviewed server interface. Use an empty IP selection on v1.
#[derive(Clone, Copy)]
pub struct MetalInterface<'a> {
    /// Private Network UUID, checked for the target project and region.
    pub network: &'a str,
    /// In v3, ordered IPAM UUIDs or an explicit approval of automatic selection.
    pub ips: &'a [&'a str],
}

/// Independently checked destination server in the selected zone and project.
#[derive(Clone, Copy)]
pub struct MetalTarget<'a> {
    /// Exact destination server UUID.
    pub server: &'a str,
    /// Current flexible IP count, including pending attachments.
    pub used: u32,
}

/// Specific changes to the physical server's networking. Read-only operations
/// use `MetalChange::Observe` instead. Reconcile transitional results before
/// reusing an IP, changing its MAC, or releasing it.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum MetalNetwork<'a> {
    /// Replace the physical IP's reverse DNS record, not a flexible IP.
    Reverse(&'a str),
    /// Connect a server to one more Private Network.
    Add {
        /// Complete current Private Network UUIDs.
        current: &'a [&'a str],
        /// New interface, including any IPAM selection.
        interface: MetalInterface<'a>,
    },
    /// Approve destructive replacement of every interface, including removals.
    Replace {
        /// Complete current Private Network UUIDs.
        current: &'a [&'a str],
        /// Complete desired selection. Empty disconnects everything.
        interfaces: &'a [MetalInterface<'a>],
    },
    /// Remove one existing network identified by the reviewed URL.
    Remove {
        /// Complete current Private Network UUIDs.
        current: &'a [&'a str],
    },
    /// Billable flexible IP allocation.
    Allocate {
        /// Remaining project quota for the requested family, checked before ordering.
        available: u32,
        /// True for an IPv6 block; false for one IPv4 address.
        ipv6: bool,
        /// Attach on allocation, after checking destination capacity.
        target: Option<MetalTarget<'a>>,
        /// Exact requested reverse name, if any.
        reverse: Option<&'a str>,
    },
    /// Metadata update with an explicit optional reverse change.
    Edit {
        /// Exact requested reverse name, if any.
        reverse: Option<&'a str>,
    },
    /// Move a complete MAC group, or attach a single ungrouped IP.
    Attach {
        /// Complete current group in request order.
        group: &'a [MetalLease<'a>],
        /// Previous server UUID; `None` requires detached leases.
        from: Option<&'a str>,
        /// Reviewed destination with enough remaining capacity.
        target: MetalTarget<'a>,
    },
    /// Detach the complete group without releasing the IPs.
    Detach {
        /// Complete current group in request order.
        group: &'a [MetalLease<'a>],
        /// Exact server UUID, absent from the HTTP request.
        from: &'a str,
    },
    /// Detach just one member, losing its MAC membership.
    Split {
        /// Complete current MAC group, including the selected member.
        group: &'a [MetalLease<'a>],
        /// Exact current server.
        from: &'a str,
        /// One IP UUID selected for detachment.
        ip: &'a str,
    },
    /// Permanently release a ready, unattached IP without a MAC.
    Release(&'a MetalLease<'a>),
    /// Generate a virtual MAC on an IP without one.
    Generate {
        /// Checked IP observation.
        ip: &'a MetalLease<'a>,
        /// Exact hypervisor type: `vmware`, `xen` or `kvm`.
        kind: &'a str,
    },
    /// Copy a MAC between two IPs attached to the same server.
    Duplicate {
        /// IP with the MAC.
        source: &'a MetalLease<'a>,
        /// IP without a MAC.
        target: &'a MetalLease<'a>,
    },
    /// Move a MAC, removing it from the source IP.
    Move {
        /// IP with the MAC.
        source: &'a MetalLease<'a>,
        /// IP without a MAC.
        target: &'a MetalLease<'a>,
    },
    /// Remove the selected IP's virtual MAC after reviewing the group.
    DeleteMac(&'a [MetalLease<'a>]),
}
