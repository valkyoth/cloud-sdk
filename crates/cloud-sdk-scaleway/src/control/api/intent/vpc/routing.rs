use super::*;

pub(super) fn acl(s: Subject<'_>, data: &Value) -> Result<()> {
    if let Some(actual) = data.get("is_ipv6")? {
        family(s, actual.boolean()?)?;
    }
    policy(data.required("default_policy")?)?;
    let rules = data.required("rules")?.array()?;
    bounded(rules.len(), 1024)?;
    for rule in rules {
        policy(rule.required("action")?)?;
        if !rule
            .required("protocol")?
            .with_text(|v| matches!(v, "ANY" | "TCP" | "UDP" | "ICMP"))?
        {
            return Err(ContractError::Value);
        }
        for name in ["source", "destination"] {
            family(
                s,
                rule.required(name)?.with_text(Cidr::parse)??.ip.is_ipv6(),
            )?;
        }
        for (lo, hi) in [
            ("src_port_low", "src_port_high"),
            ("dst_port_low", "dst_port_high"),
        ] {
            let low = rule.required(lo)?.unsigned()?;
            let high = rule.required(hi)?.unsigned()?;
            if low > high || high > u64::from(u16::MAX) {
                return Err(ContractError::Value);
            }
        }
    }
    Ok(())
}

fn policy(value: &Value) -> Result<()> {
    if !value.with_text(|v| matches!(v, "accept" | "drop"))? {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn ingress(s: Subject<'_>, item: &Value) -> Result<()> {
    let source = item.required("source")?.with_text(Cidr::parse)??;
    let next = item.required("nexthop_resource_ip")?.with_text(ip)??;
    if item.required("is_ipv6")?.boolean()? != source.ip.is_ipv6()
        || next.is_ipv6() != source.ip.is_ipv6()
    {
        return Err(ContractError::Combination);
    }
    flag(s, "is_ipv6", next.is_ipv6())?;
    if let Some(hop) = s.get("nexthop_resource_ip")
        && ip(hop.text()?)? != next
    {
        return Err(ContractError::Scope);
    }
    item.required("nexthop_private_network_id")?
        .with_text(uuid)??;
    field(s, item, "nexthop_private_network_id")
}

pub(super) fn route(s: Subject<'_>, item: &Value, row: &Value, enriched: bool) -> Result<()> {
    let destination = item.required("destination")?.with_text(Cidr::network)??;
    flag(s, "is_ipv6", destination.ip.is_ipv6())?;
    if let Some(range) = s.query("contains")
        && !Cidr::parse(range.text()?)?.contains(destination)
    {
        return Err(ContractError::Scope);
    }
    let mut hop = None;
    for name in HOPS {
        if matches!(s.get(name), Some(Part::Null)) {
            if present(item, name)?.is_some() {
                return Err(ContractError::Scope);
            }
        } else {
            field(s, item, name)?;
        }
        if present(item, name)?.is_some() && hop.replace(name).is_some() {
            return Err(ContractError::Combination);
        }
    }
    if item.required("type")?.with_text(|v| v == "custom")? && hop.is_none() {
        return Err(ContractError::Missing);
    }
    if enriched {
        echoes(s, row)?;
        if row.get("vpc_id")?.is_some() {
            field(s, row, "vpc_id")?;
        }
        field(s, row, "nexthop_resource_type")?;
        if let Some(next) = present(row, "nexthop_ip")?
            && next.with_text(ip)??.is_ipv6() != destination.ip.is_ipv6()
        {
            return Err(ContractError::Combination);
        }
    }
    Ok(())
}
