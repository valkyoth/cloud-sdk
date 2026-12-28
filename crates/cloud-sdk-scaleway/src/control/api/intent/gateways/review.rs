use super::*;
use crate::identity::{ResourceId, Zone};

/// Independently observed project, zone and target for one Public Gateway
/// operation. Does not grant transport authority or replace cost approval.
#[derive(Clone, Copy, Default)]
#[must_use]
pub struct GatewayReview<'a> {
    operation: &'static str,
    project: Option<ProjectId<'a>>,
    zone: Option<Zone>,
    target: Option<ResourceId<'a>>,
    gateways: Option<&'a [ResourceId<'a>]>,
    peer: Option<ResourceId<'a>>,
    reservation: Option<ResourceId<'a>>,
    offer: Option<&'a str>,
    pub(super) listener: Option<Option<u16>>,
    pub(super) replace: bool,
    pub(super) expose: bool,
    pub(super) worldwide: bool,
    default_route: bool,
    smtp: bool,
    release: bool,
    detach: bool,
}

impl<'a> Intent<'a> {
    /// Confirm only the reviewed Public Gateway operation and its side effects.
    pub const fn public_gateway(mut self, review: GatewayReview<'a>) -> Self {
        self.approval = Approval::Gateways(review);
        self
    }
}

impl<'a> GatewayReview<'a> {
    /// Review one operation after checking ownership, IPAM mode and current
    /// status. Use the path ID, or the gateway ID for child creation, bulk PAT
    /// replacement and child listings. Use `None` for new gateways and IPs.
    pub fn new<O: Operation>(
        project: ProjectId<'a>,
        zone: Zone,
        target: Option<ResourceId<'a>>,
    ) -> Self {
        Self {
            operation: O::ID,
            project: Some(project),
            zone: Some(zone),
            target,
            ..Self::default()
        }
    }

    /// Bind the entire ordered gateway selector for a multi-gateway
    /// network or PAT listing. Check each gateway's project and zone first.
    pub const fn gateway_ids(mut self, ids: &'a [ResourceId<'a>]) -> Self {
        self.gateways = Some(ids);
        self.target = None;
        self
    }

    /// Check the other resource's project, locality and availability:
    /// Private Network, existing flexible IP, or the IP's destination gateway.
    pub const fn peer(mut self, id: ResourceId<'a>) -> Self {
        self.peer = Some(id);
        self
    }

    /// Confirm this booked IPAM address belongs to the selected Private Network.
    pub const fn reservation(mut self, id: ResourceId<'a>) -> Self {
        self.reservation = Some(id);
        self
    }

    /// Confirm availability and pricing of the exact commercial type.
    pub const fn offer(mut self, name: &'a str) -> Self {
        self.offer = Some(name);
        self
    }

    /// Confirm existing PAT rules were reviewed and specify the current
    /// bastion port, or `None` if the bastion is disabled.
    pub const fn pat_listener(mut self, port: Option<u16>) -> Self {
        self.listener = Some(port);
        self
    }

    /// Accept replacing the entire PAT or bastion set, including removals.
    pub const fn replace_all(mut self) -> Self {
        self.replace = true;
        self
    }

    /// Authorize bastion access or SSH key imports after reviewing exposure.
    /// A first activation may admit every IPv4 source.
    pub const fn bastion(mut self, allow_world: bool) -> Self {
        self.expose = true;
        self.worldwide = allow_world;
        self
    }

    /// Accept advertising the default route, including the resulting NAT.
    pub const fn advertise_default_route(mut self) -> Self {
        self.default_route = true;
        self
    }

    /// Confirm that opening outbound SMTP is appropriate and permitted.
    pub const fn allow_smtp(mut self) -> Self {
        self.smtp = true;
        self
    }

    /// Confirm irreversible release of the gateway's public IP with deletion.
    pub const fn release_ip(mut self) -> Self {
        self.release = true;
        self
    }

    /// Confirm disconnecting the flexible IP from its current gateway.
    pub const fn detach_ip(mut self) -> Self {
        self.detach = true;
        self
    }

    pub(super) fn check(self, s: Subject<'_>, spec: &Spec, action: &str) -> Result<()> {
        if spec.key != self.operation {
            return Err(ContractError::Intent);
        }
        if self.project != s.account().project()
            || self.zone.map(Locality::Zonal) != Some(s.destination.locality())
        {
            return Err(ContractError::Scope);
        }
        if let Some(expected) = self.gateways {
            let Some(Part::Array(ids)) = s.query("gateway_ids") else {
                return Err(ContractError::Scope);
            };
            if expected.is_empty()
                || expected.len() != ids.len()
                || !expected
                    .iter()
                    .zip(ids)
                    .all(|(id, p)| p.text() == Ok(id.as_str()))
            {
                return Err(ContractError::Scope);
            }
            return Ok(());
        }
        let target = match action {
            "ListGatewayNetworks" | "ListPatRules" => {
                let Some(Part::Array(ids)) = s.query("gateway_ids") else {
                    return Err(ContractError::Scope);
                };
                let [id] = ids.as_slice() else {
                    return Err(ContractError::Scope);
                };
                Some(id.text()?)
            }
            "CreateGateway" | "CreateIP" => None,
            "CreateGatewayNetwork" | "CreatePatRule" | "SetPatRules" => {
                Some(text(s, "gateway_id")?)
            }
            _ => Some(
                s.fields
                    .iter()
                    .find(|f| f.field.location == Location::Path && f.field.name.ends_with("_id"))
                    .ok_or(ContractError::Route)?
                    .part
                    .text()?,
            ),
        };
        if target != self.target.map(ResourceId::as_str) {
            return Err(ContractError::Scope);
        }

        let peer = match action {
            "CreateGateway" => s.get("ip_id"),
            "CreateGatewayNetwork" => s.get("private_network_id"),
            "UpdateIP" => s.get("gateway_id").filter(|p| !matches!(p, Part::Text(""))),
            _ => None,
        };
        if peer.map(Part::text).transpose()? != self.peer.map(ResourceId::as_str)
            || s.get("ipam_ip_id").map(Part::text).transpose()?
                != self.reservation.map(ResourceId::as_str)
        {
            return Err(ContractError::Scope);
        }
        let yes = |key| matches!(s.get(key), Some(Part::Bool(true)));
        if matches!(action, "CreateGateway" | "UpgradeGateway")
            && s.get("type").map(Part::text).transpose()? != self.offer
            || yes("push_default_route") && !self.default_route
            || yes("enable_smtp") && !self.smtp
            || yes("enable_bastion") && !self.worldwide
            || (action == "RefreshSSHKeys" || s.get("bastion_port").is_some()) && !self.expose
            || matches!(action, "SetPatRules" | "SetBastionAllowedIPs") && !self.replace
            || action == "DeleteGateway" && yes("delete_ip") != self.release
            || action == "UpdateIP"
                && matches!(s.get("gateway_id"), Some(Part::Text(""))) != self.detach
        {
            return Err(ContractError::Intent);
        }
        Ok(())
    }
}
