//! Retain only the checked read needed to validate implicit PATCH fields or
//! immutable associations. Borrow the protected result rather than copying IDs.
use super::*;

#[derive(Clone, Copy)]
enum Observation<'a> {
    Network(&'a ControlResponse<v2::GetPrivateNetwork>),
    Route(&'a ControlResponse<v2::GetRoute>),
    Ingress(&'a ControlResponse<v2::GetIngressRule>),
    Ip(&'a ControlResponse<ipam::GetIP>),
}

impl<'a> Intent<'a> {
    fn vpc_observation(self) -> Option<Observation<'a>> {
        let Approval::Vpc(review) = self.approval else {
            return None;
        };
        use VpcChange::*;
        match review.change {
            EnableDhcp(_, pn) | BookIp(_, pn) => Some(Observation::Network(pn)),
            UpdateRoute(_, _, current, _) => Some(Observation::Route(current)),
            UpdateIngress(_, old, ..) => Some(Observation::Ingress(old)),
            AttachIp(_, old) | DetachIp(_, old) | MoveIp(_, old) | UpdateIp(_, old) => {
                Some(Observation::Ip(old))
            }
            _ => None,
        }
    }
}

fn unchanged(original: Presence<Observed<'_>>, item: &Value, name: &str) -> Result<()> {
    original
        .required()?
        .inspect(|v| equal(item.required(name)?, v))?
}

pub(super) fn check(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    use Observation::*;
    match (op, s.intent.vpc_observation()) {
        ("EnableDHCP", Some(Network(read))) => unchanged(
            read.data()?.get(v2::PrivateNetwork::VPC_ID)?,
            data,
            "vpc_id",
        ),
        ("BookIP", Some(Network(read))) => {
            let allocation = data.required("address")?.with_text(Cidr::parse)??;
            changes::contains(&read.data()?, allocation.ip.is_ipv6(), Some(allocation.ip))
        }
        ("UpdateRoute", Some(Route(read))) => {
            use v2::Route as R;
            let old = read.data()?;
            unchanged(old.get(R::VPC_ID)?, data, "vpc_id")?;
            if s.get("destination").is_none() {
                let previous = old
                    .get(R::DESTINATION)?
                    .required()?
                    .inspect(Cidr::network)??;
                if previous != data.required("destination")?.with_text(Cidr::network)?? {
                    return Err(ContractError::Scope);
                }
            }
            if HOPS.iter().all(|key| s.get(key).is_none()) {
                for field in [
                    R::NEXTHOP_RESOURCE_ID,
                    R::NEXTHOP_PRIVATE_NETWORK_ID,
                    R::NEXTHOP_VPC_CONNECTOR_ID,
                ] {
                    let name = field.name();
                    if let Presence::Value(expected) = old.get(field)? {
                        expected.inspect(|v| equal(data.required(name)?, v))??;
                    }
                }
            }
            Ok(())
        }
        ("UpdateIngressRule", Some(Ingress(read))) => {
            use v2::IngressRule as R;
            let old = read.data()?;
            unchanged(old.get(R::VPC_ID)?, data, "vpc_id")?;
            if s.get("nexthop_private_network_id").is_none() {
                unchanged(
                    old.get(R::NEXTHOP_PRIVATE_NETWORK_ID)?,
                    data,
                    "nexthop_private_network_id",
                )?;
            }
            if s.get("nexthop_resource_ip").is_none()
                && old.get(R::NEXTHOP_RESOURCE_IP)?.required()?.inspect(ip)??
                    != data.required("nexthop_resource_ip")?.with_text(ip)??
            {
                return Err(ContractError::Scope);
            }
            if s.get("source").is_none() {
                let before = old.get(R::SOURCE)?.required()?.inspect(Cidr::parse)??;
                let after = data.required("source")?.with_text(Cidr::parse)??;
                if !(before.contains(after) && after.contains(before)) {
                    return Err(ContractError::Scope);
                }
            }
            Ok(())
        }
        ("AttachIP" | "DetachIP" | "MoveIP" | "UpdateIP", Some(Ip(read))) => {
            let old = read.data()?;
            if old
                .get(ipam::IP::ADDRESS)?
                .required()?
                .inspect(Cidr::parse)??
                != data.required("address")?.with_text(Cidr::parse)??
            {
                return Err(ContractError::Scope);
            }
            let source = old.get(ipam::IP::SOURCE)?.required()?;
            let actual = data.required("source")?;
            use ipam::Source as S;
            for field in [S::PRIVATE_NETWORK_ID, S::SUBNET_ID, S::VPC_ID, S::ZONAL] {
                let name = field.name();
                if let Presence::Value(value) = source.get(field)? {
                    value.inspect(|v| equal(actual.required(name)?, v))??;
                }
            }
            if let Presence::Value(v) = source.get(S::REGIONAL)?
                && actual.required("regional")?.boolean()? != v
            {
                return Err(ContractError::Scope);
            }
            if op == "UpdateIP" {
                match (old.get(ipam::IP::RESOURCE)?, data.get("resource")?) {
                    (Presence::Absent, None) => {}
                    (Presence::Value(before), Some(after)) => {
                        unchanged(before.get(ipam::Resource::ID)?, after, "id")?;
                        unchanged(before.get(ipam::Resource::TYPE_)?, after, "type")?;
                    }
                    _ => return Err(ContractError::Scope),
                }
            }
            Ok(())
        }
        (
            "EnableDHCP" | "BookIP" | "UpdateRoute" | "UpdateIngressRule" | "AttachIP" | "DetachIP"
            | "MoveIP" | "UpdateIP",
            _,
        ) => Err(ContractError::Intent),
        _ => Ok(()),
    }
}
