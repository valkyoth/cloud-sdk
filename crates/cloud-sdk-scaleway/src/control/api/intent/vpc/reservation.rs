use super::*;
use changes::{confirmed, contains, get, network, object, observed, owner, required};
use net::{hostname, mac};

pub(super) fn book(s: Subject<'_>, parent: &ControlResponse<v2::GetPrivateNetwork>) -> Result<()> {
    let source = object(s.get("source").ok_or(ContractError::Missing)?)?;
    // BookIP is narrower than ListIPs: only the Private Network pool is reservable.
    if source.len() != 1 {
        return Err(ContractError::Combination);
    }
    let network_id = get(source, "private_network_id")?.text()?;
    uuid(network_id)?;
    let network = network(s, parent, network_id)?;
    let v6 = matches!(s.get("is_ipv6"), Some(Part::Bool(true)));
    let addr = s.get("address").map(|v| ip(v.text()?)).transpose()?;
    if addr.is_some_and(|v| v.is_ipv6() != v6) {
        return Err(ContractError::Combination);
    }
    contains(&network, v6, addr)?;
    if let Some(p) = s.get("resource") {
        device(p)?;
    }
    Ok(())
}

pub(super) fn device<'a>(part: &'a Part<'a>) -> Result<([u8; 6], Option<&'a str>)> {
    let fields = object(part)?;
    let address = mac(get(fields, "mac_address")?.text()?)?;
    let name = match input::find(fields, Location::Body, "name") {
        None | Some(Part::Null) => None,
        Some(p) => {
            let name = p.text()?;
            hostname(name)?;
            Some(name)
        }
    };
    Ok((address, name))
}

fn checked<'a>(
    s: Subject<'_>,
    current: &'a ControlResponse<ipam::GetIP>,
    id: &str,
) -> Result<View<'a, ipam::IP>> {
    use ipam::IP;
    let item = current.data()?;
    observed(item.get(IP::ID)?, id)?;
    observed(item.get(IP::REGION)?, region(s)?.as_str())?;
    owner(s, item.get(IP::PROJECT_ID)?, None)?;
    Ok(item)
}

fn unused(item: &View<'_, ipam::IP>) -> Result<()> {
    confirmed(matches!(item.get(ipam::IP::RESOURCE)?, Presence::Absent))
}

pub(super) fn release(s: Subject<'_>, current: &[&ControlResponse<ipam::GetIP>]) -> Result<()> {
    let Some(Part::Array(ids)) = s.get("ip_ids") else {
        return Err(ContractError::Missing);
    };
    if ids.is_empty() {
        return Err(ContractError::Missing);
    }
    confirmed(ids.len() == current.len())?;
    for (id, observed) in ids.iter().zip(current) {
        unused(&checked(s, observed, id.text()?)?)?;
    }
    Ok(())
}

pub(super) fn change(
    s: Subject<'_>,
    current: &ControlResponse<ipam::GetIP>,
    op: &str,
) -> Result<()> {
    use ipam::{IP, Resource as R, Source};
    let item = checked(s, current, required(s, "ip_id")?)?;
    match op {
        "ReleaseIP" => return unused(&item),
        "UpdateIP" => {
            if let Some(Part::Array(list)) = s.get("reverses") {
                let allocation = item.get(IP::ADDRESS)?.required()?.inspect(Cidr::parse)??;
                reverses(allocation, list)?;
            }
            return Ok(());
        }
        _ => {}
    }
    let source = item.get(IP::SOURCE)?.required()?;
    confirmed(
        matches!(source.get(Source::PRIVATE_NETWORK_ID)?, Presence::Value(_))
            || matches!(source.get(Source::SUBNET_ID)?, Presence::Value(_)),
    )?;
    let custom = |name| device(s.get(name).ok_or(ContractError::Missing)?);
    if op == "AttachIP" {
        unused(&item)?;
        custom("resource")?;
        return Ok(());
    }
    let attached = item.get(IP::RESOURCE)?.required()?;
    confirmed(
        attached
            .get(R::TYPE_)?
            .required()?
            .inspect(|kind| kind == "custom")?,
    )?;
    let (from, name) = custom(if op == "MoveIP" {
        "from_resource"
    } else {
        "resource"
    })?;
    confirmed(from == attached.get(R::MAC_ADDRESS)?.required()?.inspect(mac)??)?;
    if let Some(name) = name {
        observed(attached.get(R::NAME)?, name)?;
    }
    if op == "MoveIP" && custom("to_resource")?.0 == from {
        return Err(ContractError::Combination);
    }
    Ok(())
}

fn reverses(allocation: Cidr, list: &[Part<'_>]) -> Result<()> {
    bounded(list.len(), 256)?;
    let mut seen = alloc::vec::Vec::new();
    seen.try_reserve_exact(list.len())
        .map_err(|_| ContractError::Allocation)?;
    for item in list {
        let fields = object(item)?;
        hostname(get(fields, "hostname")?.text()?)?;
        let addr = match input::find(fields, Location::Body, "address") {
            Some(Part::Text(v)) => ip(v)?,
            None | Some(Part::Null) => allocation.ip,
            _ => return Err(ContractError::Value),
        };
        if !allocation.matches(addr) {
            return Err(ContractError::Scope);
        }
        if seen.contains(&addr) {
            return Err(ContractError::Duplicate);
        }
        seen.push(addr);
    }
    Ok(())
}
