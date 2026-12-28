use super::*;

type Filters<'a> = (bool, Option<&'a [&'a str]>, Option<&'a [&'a str]>);

/// Independent evidence for one regional InterLink or Site-to-Site VPN write.
///
/// Obtain fresh state for **all** referenced resources before constructing
/// this value. This does not grant transport permission or replace the
/// workflow's cost, destructive-action or freshness checks.
#[derive(Clone, Copy, Default)]
#[must_use]
pub struct InterlinkReview<'a> {
    operation: &'static str,
    project: Option<ProjectId<'a>>,
    region: Option<Region>,
    target: Option<ResourceId<'a>>,
    host: Option<(bool, ResourceId<'a>, ResourceId<'a>, u64)>,
    peering: (Option<u16>, Option<u32>),
    pub(super) customer: (Option<&'a str>, Option<&'a str>, Option<u32>),
    peer: Option<ResourceId<'a>>,
    pub(super) policies: [Option<ResourceId<'a>>; 2],
    pub(super) filters: Option<Filters<'a>>,
    pub(super) default_routes: bool,
    pub(super) gateway: Option<(&'a str, ResourceId<'a>, Option<Zone>)>,
    pub(super) ipam: [Option<ResourceId<'a>>; 4],
    pub(super) tunnel: Option<(ResourceId<'a>, ResourceId<'a>, bool)>,
    pub(super) secret: Option<(Option<ResourceId<'a>>, Option<u32>)>,
    pub(super) renew: Option<Option<bool>>,
    pub(super) generate: bool,
    propagation: bool,
    continuity: bool,
}

impl<'a> Intent<'a> {
    /// Confirm only the reviewed connectivity change, including its side effects.
    pub const fn connectivity(mut self, review: &'a InterlinkReview<'a>) -> Self {
        self.approval = Approval::Interlink(review);
        self
    }
}

impl<'a> InterlinkReview<'a> {
    /// Bind one operation to an independently checked project, region and
    /// path ID. For creation pass `None` and check all parent resources.
    pub fn new<O: Operation>(
        project: ProjectId<'a>,
        region: Region,
        target: Option<ResourceId<'a>>,
    ) -> Self {
        Self {
            operation: O::ID,
            project: Some(project),
            region: Some(region),
            target,
            ..Self::default()
        }
    }

    /// Check the partner serves this PoP and has confirmed availability
    /// and charges for this exact bandwidth.
    pub const fn hosted(mut self, pop: ResourceId<'a>, partner: ResourceId<'a>, mbps: u64) -> Self {
        self.host = Some((true, pop, partner, mbps));
        self
    }

    /// Check dedicated connection ownership, active state, PoP, free VLAN,
    /// supported link rate, remaining capacity and pricing.
    pub const fn dedicated(
        mut self,
        pop: ResourceId<'a>,
        connection: ResourceId<'a>,
        mbps: u64,
    ) -> Self {
        self.host = Some((false, pop, connection, mbps));
        self
    }

    /// Confirm explicit VLAN and peer ASN choices on a self-hosted link.
    /// Omit the VLAN for an ASN-only change. Check continuity for changes.
    pub const fn peering(mut self, vlan: Option<u16>, asn: Option<u32>) -> Self {
        self.peering = (vlan, asn);
        self
    }

    /// Confirm the exact customer gateway addresses and ASN sent in
    /// this create or patch. Omit values left unchanged by a patch.
    pub const fn customer(
        mut self,
        ipv4: Option<&'a str>,
        ipv6: Option<&'a str>,
        asn: Option<u32>,
    ) -> Self {
        self.customer = (ipv4, ipv6, asn);
        self
    }

    /// Bind a VPC attachment or an InterLink policy action to its checked peer ID.
    pub const fn peer(mut self, peer: ResourceId<'a>) -> Self {
        self.peer = Some(peer);
        self
    }

    /// Confirm the exact policy in each requested BGP family after
    /// checking ownership, prefixes and session compatibility. Applies to
    /// new links and VPN connections, or VPN set/detach actions.
    pub const fn policies(
        mut self,
        v4: Option<ResourceId<'a>>,
        v6: Option<ResourceId<'a>>,
    ) -> Self {
        self.policies = [v4, v6];
        self
    }

    /// Check the policy's family and the entire replacement in each
    /// direction. Omission (`None`) differs from clearing (`Some(&[])`).
    pub const fn filters(
        mut self,
        ipv6: bool,
        incoming: Option<&'a [&'a str]>,
        outgoing: Option<&'a [&'a str]>,
    ) -> Self {
        self.filters = Some((ipv6, incoming, outgoing));
        self
    }

    /// Accept a default route or a set covering a whole address family.
    pub const fn default_routes(mut self) -> Self {
        self.default_routes = true;
        self
    }

    /// Confirm route exchange on the checked VPC, including both
    /// directions of every attached policy and current peer state.
    pub const fn propagate(mut self) -> Self {
        self.propagation = true;
        self
    }

    /// Confirm a working independent path, or accept an outage, before
    /// disrupting an existing attachment, route, key or tunnel.
    pub const fn continuity(mut self) -> Self {
        self.continuity = true;
        self
    }

    /// Check VPN offer, charges, quotas, immutable Private Network
    /// attachment and optional placement (`None` permits automatic placement).
    pub const fn vpn_gateway(
        mut self,
        offer: &'a str,
        network: ResourceId<'a>,
        zone: Option<Zone>,
    ) -> Self {
        self.gateway = Some((offer, network, zone));
        self
    }

    /// Confirm each reserved address's ownership, network and family.
    /// Each pair is ordered IPv4, IPv6. Omission permits provider allocation.
    pub const fn reservations(
        mut self,
        public: [Option<ResourceId<'a>>; 2],
        private: [Option<ResourceId<'a>>; 2],
    ) -> Self {
        let [v4, v6] = public;
        let [p4, p6] = private;
        self.ipam = [v4, v6, p4, p6];
        self
    }

    /// Confirm active gateways, available capacity and matching public
    /// address family for this IPsec connection.
    pub const fn tunnel(
        mut self,
        vpn: ResourceId<'a>,
        customer: ResourceId<'a>,
        ipv6: bool,
    ) -> Self {
        self.tunnel = Some((vpn, customer, ipv6));
        self
    }

    /// Check the exact Secret Manager reference. Omit the revision to
    /// accept the latest revision on create/change. For revision-only
    /// patches, use `None` for the ID to retain the current secret.
    pub const fn secret(mut self, id: Option<ResourceId<'a>>, revision: Option<u32>) -> Self {
        self.secret = Some((id, revision));
        self
    }

    /// Permit automatic creation of a new Secret Manager secret with the tunnel.
    pub const fn generate_secret(mut self) -> Self {
        self.generate = true;
        self
    }

    /// Confirm generating a revision (`Some(true)`), switching to the
    /// latest (`Some(false)`) or explicitly accepting the API default (`None`).
    pub const fn renew(mut self, generate: Option<bool>) -> Self {
        self.renew = Some(generate);
        self
    }

    pub(super) fn check(&self, s: Subject<'_>, spec: &Spec, op: &str, vpn: bool) -> Result<()> {
        if spec.key != self.operation {
            return Err(ContractError::Intent);
        }
        let target = s
            .fields
            .iter()
            .find(|f| f.field.location == Location::Path && f.field.name.ends_with("_id"));
        if self.project != s.account().project()
            || self.region.map(Locality::Regional) != Some(s.destination.locality())
            || self.target.map(ResourceId::as_str) != target.map(|f| f.part.text()).transpose()?
        {
            return Err(ContractError::Scope);
        }
        if (spec.risk == crate::workflow::Risk::Destructive
            || op == "UpdateLink" && s.get("peer_asn").is_some())
            && !self.continuity
            || (op == "EnableRoutePropagation"
                || matches!(s.get("enable_route_propagation"), Some(Part::Bool(true))))
                && !self.propagation
        {
            return Err(ContractError::Intent);
        }
        if op == "CreateLink" {
            let (hosted, pop, host, rate) = self.host.ok_or(ContractError::Intent)?;
            if hosted && (s.get("vlan").is_some() || s.get("peer_asn").is_some()) {
                return Err(ContractError::Combination);
            }
            if hosted && !(100..=25_000).contains(&rate) {
                return Err(ContractError::Value);
            }
            let field = if hosted {
                "partner_id"
            } else {
                "connection_id"
            };
            if pop == host
                || Some(pop.as_str()) != text(s, "pop_id")?
                || Some(host.as_str()) != text(s, field)?
                || !matches!(s.get("bandwidth_mbps"), Some(Part::Unsigned(n)) if rate == *n)
            {
                return Err(ContractError::Scope);
            }
        }

        if matches!(op, "CreateLink" | "UpdateLink")
            && (self.peering.0.map(i128::from) != s.get("vlan").map(Part::integer).transpose()?
                || self.peering.1.map(i128::from)
                    != s.get("peer_asn").map(Part::integer).transpose()?)
        {
            return Err(ContractError::Scope);
        }
        let peer = match op {
            "AttachVpc" => text(s, "vpc_id")?,
            "AttachRoutingPolicy" | "DetachRoutingPolicy" | "SetRoutingPolicy" if !vpn => {
                text(s, "routing_policy_id")?
            }
            _ => None,
        };
        if peer != self.peer.map(ResourceId::as_str) {
            return Err(ContractError::Scope);
        }
        let policies = match op {
            "CreateLink" => [
                text(s, "routing_policy_v4_id")?,
                text(s, "routing_policy_v6_id")?,
            ],
            "DetachRoutingPolicy" | "SetRoutingPolicy" if vpn => {
                let ids = [text(s, "routing_policy_v4")?, text(s, "routing_policy_v6")?];
                if ids.iter().flatten().count() != 1 {
                    return Err(ContractError::Combination);
                }
                ids
            }
            "CreateConnection" => [
                nested_text(s.get("bgp_config_ipv4"), "routing_policy_id")?,
                nested_text(s.get("bgp_config_ipv6"), "routing_policy_id")?,
            ],
            _ => [None, None],
        };
        if policies != self.policies.map(|id| id.map(ResourceId::as_str))
            || matches!(policies, [Some(a), Some(b)] if a == b)
        {
            return Err(ContractError::Scope);
        }
        Ok(())
    }
}
