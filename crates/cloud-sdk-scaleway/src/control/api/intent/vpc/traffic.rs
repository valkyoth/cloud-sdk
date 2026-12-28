use super::*;
use changes::{
    confirmed, contains, description, get, network, object, observed, owner, required, vpc,
};

pub(super) fn route(
    s: Subject<'_>,
    parent: &ControlResponse<v2::GetVPC>,
    current: Option<&ControlResponse<v2::GetRoute>>,
    default: bool,
) -> Result<()> {
    use v2::Route as R;
    let vpc = vpc(s, parent)?;
    confirmed(vpc.get(v2::VPC::ROUTING_ENABLED)?.required()?)?;
    let destination = s
        .get("destination")
        .map(|v| Cidr::network(v.text()?))
        .transpose()?;
    let mut affects_default = destination.is_some_and(Cidr::default_route);
    let mut replaced = None;
    let mut supplied = 0usize;
    for name in HOPS {
        match s.get(name) {
            Some(Part::Null) => {
                if replaced.replace(name).is_some() {
                    return Err(ContractError::Combination);
                }
            }
            Some(_) => supplied = supplied.saturating_add(1),
            None => {}
        }
    }
    if supplied > 1 || (current.is_none() || replaced.is_some()) && supplied == 0 {
        return Err(ContractError::Combination);
    }
    if let Some(record) = current {
        let item = record.data()?;
        observed(item.get(R::ID)?, required(s, "route_id")?)?;
        observed(item.get(R::REGION)?, region(s)?.as_str())?;
        vpc.get(v2::VPC::ID)?
            .required()?
            .inspect(|id| observed(item.get(R::VPC_ID)?, id))??;
        confirmed(
            !item.get(R::IS_READ_ONLY)?.required()?
                && item
                    .get(R::TYPE_)?
                    .required()?
                    .inspect(|kind| kind == "custom")?,
        )?;
        let previous = item
            .get(R::DESTINATION)?
            .required()?
            .inspect(Cidr::network)??;
        affects_default |= previous.default_route();
        if let Some(name) = replaced {
            let field = match name {
                "nexthop_resource_id" => R::NEXTHOP_RESOURCE_ID,
                "nexthop_private_network_id" => R::NEXTHOP_PRIVATE_NETWORK_ID,
                _ => R::NEXTHOP_VPC_CONNECTOR_ID,
            };
            item.get(field)?.required()?;
        }
    }
    confirmed(default == affects_default)
}

pub(super) fn ingress(
    s: Subject<'_>,
    current: Option<&ControlResponse<v2::GetIngressRule>>,
    parent: &ControlResponse<v2::GetPrivateNetwork>,
    wide: bool,
) -> Result<()> {
    use v2::{IngressRule as R, PrivateNetwork as P};
    let mut source = s
        .get("source")
        .map(|v| Cidr::parse(v.text()?))
        .transpose()?;
    let mut hop = s
        .get("nexthop_resource_ip")
        .map(|v| ip(v.text()?))
        .transpose()?;
    let mut affects_all = source.is_some_and(Cidr::default_route);
    let pn_id = s.get("nexthop_private_network_id");
    let pn = if let Some(record) = current {
        let rule = record.data()?;
        owner(
            s,
            rule.get(R::PROJECT_ID)?,
            Some(rule.get(R::ORGANIZATION_ID)?),
        )?;
        observed(rule.get(R::ID)?, required(s, "rule_id")?)?;
        observed(rule.get(R::REGION)?, region(s)?.as_str())?;
        let old = rule.get(R::SOURCE)?.required()?.inspect(Cidr::parse)??;
        affects_all |= old.default_route();
        source.get_or_insert(old);
        if hop.is_none() {
            hop = Some(
                rule.get(R::NEXTHOP_RESOURCE_IP)?
                    .required()?
                    .inspect(ip)??,
            );
        }
        let pn = match pn_id {
            Some(p) => network(s, parent, p.text()?)?,
            None => rule
                .get(R::NEXTHOP_PRIVATE_NETWORK_ID)?
                .required()?
                .inspect(|id| network(s, parent, id))??,
        };
        rule.get(R::VPC_ID)?
            .required()?
            .inspect(|id| observed(pn.get(P::VPC_ID)?, id))??;
        pn
    } else {
        let pn = network(s, parent, required(s, "nexthop_private_network_id")?)?;
        observed(pn.get(P::VPC_ID)?, required(s, "vpc_id")?)?;
        pn
    };
    let addr = hop.ok_or(ContractError::Missing)?;
    if source.ok_or(ContractError::Missing)?.ip.is_ipv6() != addr.is_ipv6() {
        return Err(ContractError::Combination);
    }
    contains(&pn, addr.is_ipv6(), Some(addr))?;
    confirmed(wide == affects_all)
}

fn accept(value: &str) -> Result<bool> {
    match value {
        "accept" => Ok(true),
        "drop" => Ok(false),
        _ => Err(ContractError::Value),
    }
}

pub(super) fn acl(s: Subject<'_>, default_accept: bool, accept_rules: bool) -> Result<()> {
    confirmed(accept(required(s, "default_policy")?)? == default_accept)?;
    let Some(Part::Array(rules)) = s.get("rules") else {
        return Err(ContractError::Missing);
    };
    bounded(rules.len(), 1024)?;
    let mut allows = false;
    for entry in rules {
        let rule = object(entry)?;
        let protocol = get(rule, "protocol")?.text()?;
        allows |= accept(get(rule, "action")?.text()?)?;
        if let Part::Text(value) = get(rule, "description")? {
            description(value)?;
        }
        for field in ["source", "destination"] {
            family(s, Cidr::parse(get(rule, field)?.text()?)?.ip.is_ipv6())?;
        }
        for (lo, hi) in [
            ("src_port_low", "src_port_high"),
            ("dst_port_low", "dst_port_high"),
        ] {
            let low = get(rule, lo)?.integer()?;
            let high = get(rule, hi)?.integer()?;
            if low > high || high > i128::from(u16::MAX) {
                return Err(ContractError::Value);
            }
            // Protocols without ports must not suggest a narrower exception.
            if matches!(protocol, "ANY" | "ICMP")
                && !matches!((low, high), (0, 0 | 65535) | (1, 65535))
            {
                return Err(ContractError::Combination);
            }
        }
    }
    confirmed(allows == accept_rules)
}

impl v2::AclRuleInput {
    /// Construct a complete ACL rule with an explicit JSON null description.
    ///
    /// The field is required, not omittable. For text descriptions use
    /// [Self::object]. Both port pairs are inclusive (low, high).
    pub fn without_description<'a>(
        protocol: &'a str,
        source: &'a str,
        source_ports: (u16, u16),
        destination: &'a str,
        destination_ports: (u16, u16),
        action: &'a str,
    ) -> Result<Record<'a, Self>> {
        Record::empty()
            .with(Self::PROTOCOL, protocol)?
            .with(Self::SOURCE, source)?
            .with(Self::SRC_PORT_LOW, u32::from(source_ports.0))?
            .with(Self::SRC_PORT_HIGH, u32::from(source_ports.1))?
            .with(Self::DESTINATION, destination)?
            .with(Self::DST_PORT_LOW, u32::from(destination_ports.0))?
            .with(Self::DST_PORT_HIGH, u32::from(destination_ports.1))?
            .with(Self::ACTION, action)?
            .with_null(Self::DESCRIPTION)
    }
}
