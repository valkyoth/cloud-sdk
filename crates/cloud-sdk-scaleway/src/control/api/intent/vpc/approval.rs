use super::*;

/// Independent review of a typed VPC or IPAM change and its consequences.
///
/// The first argument is the approved request, **including** nested fields,
/// order and explicit nulls. Review it against an independent change plan
/// before calling [Intent::vpc_change]. For stateful changes supply fresh,
/// checked reads. These observations are neither IAM grants nor locks.
///
/// Check all unreported ownership, eligibility and dependency constraints
/// again before issuing the separate short-lived exact-request permit.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum VpcChange<'a> {
    /// Create the reviewed VPC, including routing and transitivity choices.
    CreateVpc(&'a Record<'a, v2::CreateVPC>),
    /// Change VPC metadata.
    UpdateVpc(&'a Record<'a, v2::UpdateVPC>),
    /// Delete an empty VPC. Confirm separately whether it is the default.
    DeleteVpc(
        &'a Record<'a, v2::DeleteVPC>,
        &'a ControlResponse<v2::GetVPC>,
        bool,
    ),
    /// Permanently enable routing on a previously unrouted VPC.
    EnableRouting(
        &'a Record<'a, v2::EnableRouting>,
        &'a ControlResponse<v2::GetVPC>,
    ),
    /// Irreversibly advertise routes in a reviewed, eligible legacy VPC.
    EnableCustomRoutesPropagation(
        &'a Record<'a, v2::EnableCustomRoutesPropagation>,
        &'a ControlResponse<v2::GetVPC>,
    ),
    /// Create a network, accepting provider placement if the VPC is omitted.
    CreatePrivateNetwork(&'a Record<'a, v2::CreatePrivateNetwork>),
    /// Change network metadata or the exact default-route propagation setting.
    UpdatePrivateNetwork(&'a Record<'a, v2::UpdatePrivateNetwork>),
    /// Remove a network after verifying no attachments or reservations remain.
    DeletePrivateNetwork(&'a Record<'a, v2::DeletePrivateNetwork>),
    /// Permanently enable managed DHCP.
    EnableDhcp(
        &'a Record<'a, v2::EnableDHCP>,
        &'a ControlResponse<v2::GetPrivateNetwork>,
    ),
    /// Create one billable peering endpoint. Review the other VPC and owner.
    CreateConnector(&'a Record<'a, v2::CreateVPCConnector>),
    /// Edit connector metadata.
    UpdateConnector(&'a Record<'a, v2::UpdateVPCConnector>),
    /// Remove one side of the peering, interrupting connectivity.
    DeleteConnector(&'a Record<'a, v2::DeleteVPCConnector>),
    /// Grant Object Storage access on the selected networks.
    EnableAccess(&'a Record<'a, v2::EnableObjectStoragePrivateAccess>),
    /// Disable VPC-wide Object Storage access.
    DisableAccess(&'a Record<'a, v2::DisableObjectStoragePrivateAccess>),
    /// Grant access to one additional network.
    AddAccess(&'a Record<'a, v2::AddPrivateNetworkObjectStoragePrivateAccess>),
    /// Revoke access from one network.
    RemoveAccess(&'a Record<'a, v2::DeletePrivateNetworkObjectStoragePrivateAccess>),
    /// Replace all access memberships (an empty set removes every association).
    ReplaceAccess(&'a Record<'a, v2::SetPrivateNetworksObjectStoragePrivateAccess>),
    /// Install a route. The flag must match whether this is a default route.
    CreateRoute(
        &'a Record<'a, v2::CreateRoute>,
        &'a ControlResponse<v2::GetVPC>,
        bool,
    ),
    /// Edit a writable custom route. Confirm any old or new default route.
    UpdateRoute(
        &'a Record<'a, v2::UpdateRoute>,
        &'a ControlResponse<v2::GetVPC>,
        &'a ControlResponse<v2::GetRoute>,
        bool,
    ),
    /// Remove a writable custom route. Confirm whether it is a default route.
    DeleteRoute(
        &'a Record<'a, v2::DeleteRoute>,
        &'a ControlResponse<v2::GetVPC>,
        &'a ControlResponse<v2::GetRoute>,
        bool,
    ),
    /// Redirect to this network. Confirm a source covering the entire family.
    CreateIngress(
        &'a Record<'a, v2::CreateIngressRule>,
        &'a ControlResponse<v2::GetPrivateNetwork>,
        bool,
    ),
    /// Edit a redirect. Review the resulting network and any old or new /0 match.
    UpdateIngress(
        &'a Record<'a, v2::UpdateIngressRule>,
        &'a ControlResponse<v2::GetIngressRule>,
        &'a ControlResponse<v2::GetPrivateNetwork>,
        bool,
    ),
    /// Remove this redirect and review the resulting routing behavior.
    DeleteIngress(&'a Record<'a, v2::DeleteIngressRule>),
    /// Replace all rules. Confirm default accept and any explicit accept, in that order.
    ReplaceAcl(&'a Record<'a, v2::SetAcl>, bool, bool),
    /// Reserve a private address in the observed network.
    BookIp(
        &'a Record<'a, ipam::BookIP>,
        &'a ControlResponse<v2::GetPrivateNetwork>,
    ),
    /// Attach an unused IP to the exact custom device.
    AttachIp(
        &'a Record<'a, ipam::AttachIP>,
        &'a ControlResponse<ipam::GetIP>,
    ),
    /// Move a private IP from its current custom device to another.
    MoveIp(
        &'a Record<'a, ipam::MoveIP>,
        &'a ControlResponse<ipam::GetIP>,
    ),
    /// Detach an IP from its current custom device.
    DetachIp(
        &'a Record<'a, ipam::DetachIP>,
        &'a ControlResponse<ipam::GetIP>,
    ),
    /// Edit the observed allocation's tags or reverse records.
    UpdateIp(
        &'a Record<'a, ipam::UpdateIP>,
        &'a ControlResponse<ipam::GetIP>,
    ),
    /// Release the observed, unattached IP.
    ReleaseIp(
        &'a Record<'a, ipam::ReleaseIP>,
        &'a ControlResponse<ipam::GetIP>,
    ),
    /// Release only the observed unattached IPs in the reviewed order.
    ReleaseSet(
        &'a Record<'a, ipam::ReleaseIPSet>,
        &'a [&'a ControlResponse<ipam::GetIP>],
    ),
}

#[derive(Clone, Copy)]
pub(in crate::control::api::intent) struct Review<'a> {
    account: AccountScope<'a>,
    region: Region,
    pub(super) change: VpcChange<'a>,
}

impl<'a> Intent<'a> {
    /// Bind one reviewed network change to the exact account and region.
    ///
    /// Does not set experimental or sensitive consent or authorize dispatch.
    /// A later product review replaces this one.
    pub const fn vpc_change(
        mut self,
        account: AccountScope<'a>,
        region: Region,
        change: VpcChange<'a>,
    ) -> Self {
        self.approval = Approval::Vpc(Review {
            account,
            region,
            change,
        });
        self
    }
}

impl Review<'_> {
    pub(super) fn check(self, s: Subject<'_>, spec: &Spec) -> Result<()> {
        if self.account.project().is_none()
            || self.account != s.account()
            || self.region != region(s)?
        {
            return Err(ContractError::Scope);
        }
        match self.change {
            VpcChange::CreateVpc(req) => matches_record(s, spec, req),
            VpcChange::UpdateVpc(req) => matches_record(s, spec, req),
            VpcChange::DeleteVpc(req, ..) => matches_record(s, spec, req),
            VpcChange::EnableRouting(req, ..) => matches_record(s, spec, req),
            VpcChange::EnableCustomRoutesPropagation(req, ..) => matches_record(s, spec, req),
            VpcChange::CreatePrivateNetwork(req) => matches_record(s, spec, req),
            VpcChange::UpdatePrivateNetwork(req) => matches_record(s, spec, req),
            VpcChange::DeletePrivateNetwork(req) => matches_record(s, spec, req),
            VpcChange::EnableDhcp(req, ..) => matches_record(s, spec, req),
            VpcChange::CreateConnector(req) => matches_record(s, spec, req),
            VpcChange::UpdateConnector(req) => matches_record(s, spec, req),
            VpcChange::DeleteConnector(req) => matches_record(s, spec, req),
            VpcChange::EnableAccess(req) => matches_record(s, spec, req),
            VpcChange::DisableAccess(req) => matches_record(s, spec, req),
            VpcChange::AddAccess(req) => matches_record(s, spec, req),
            VpcChange::RemoveAccess(req) => matches_record(s, spec, req),
            VpcChange::ReplaceAccess(req) => matches_record(s, spec, req),
            VpcChange::CreateRoute(req, ..) => matches_record(s, spec, req),
            VpcChange::UpdateRoute(req, ..) => matches_record(s, spec, req),
            VpcChange::DeleteRoute(req, ..) => matches_record(s, spec, req),
            VpcChange::CreateIngress(req, ..) => matches_record(s, spec, req),
            VpcChange::UpdateIngress(req, ..) => matches_record(s, spec, req),
            VpcChange::DeleteIngress(req) => matches_record(s, spec, req),
            VpcChange::ReplaceAcl(req, ..) => matches_record(s, spec, req),
            VpcChange::BookIp(req, ..) => matches_record(s, spec, req),
            VpcChange::AttachIp(req, ..) => matches_record(s, spec, req),
            VpcChange::MoveIp(req, ..) => matches_record(s, spec, req),
            VpcChange::DetachIp(req, ..) => matches_record(s, spec, req),
            VpcChange::UpdateIp(req, ..) => matches_record(s, spec, req),
            VpcChange::ReleaseIp(req, ..) => matches_record(s, spec, req),
            VpcChange::ReleaseSet(req, ..) => matches_record(s, spec, req),
        }
    }
}

fn matches_record<O: Operation>(
    s: Subject<'_>,
    spec: &Spec,
    reviewed: &Record<'_, O>,
) -> Result<()> {
    if spec.key != O::ID || !matches_fields(s.fields, &reviewed.values) {
        return Err(ContractError::Intent);
    }
    Ok(())
}

// The generated model fixes object order, while arrays (notably first-match
// ACL rules) keep caller order. Only visit a reviewed subtree when its shape
// matches the already bounded submitted input; do not copy it or serialize it.
fn matches_fields(actual: &[Assigned<'_>], expected: &[Assigned<'_>]) -> bool {
    actual.len() == expected.len()
        && actual.iter().all(|pair| {
            input::find(expected, pair.field.location, pair.field.name)
                .is_some_and(|other| matches_part(&pair.part, other))
        })
}

fn matches_part(actual: &Part<'_>, expected: &Part<'_>) -> bool {
    match (actual, expected) {
        (Part::Text(a), Part::Text(b)) => a == b,
        (Part::Bool(a), Part::Bool(b)) => a == b,
        (Part::Unsigned(a), Part::Unsigned(b)) => a == b,
        (Part::Null, Part::Null) => true,
        (Part::Object(a), Part::Object(b)) => matches_fields(a, b),
        (Part::Array(a), Part::Array(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(item, other)| matches_part(item, other))
        }
        _ => false,
    }
}
