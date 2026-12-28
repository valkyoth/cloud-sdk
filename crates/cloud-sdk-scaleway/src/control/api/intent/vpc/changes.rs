use super::*;

pub(super) fn check(s: Subject<'_>, spec: &Spec, op: &str, change: VpcChange<'_>) -> Result<()> {
    if spec.method == Method::Patch && !s.fields.iter().any(|f| f.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    for f in s.fields {
        match (f.field.name, &f.part) {
            ("description", Part::Text(v)) => description(v)?,
            ("description" | "tags", Part::Null) => {}
            (name, Part::Null) if op == "UpdateRoute" && HOPS.contains(&name) => {}
            (_, Part::Null) => return Err(ContractError::Value),
            _ => {}
        }
    }
    use VpcChange::*;
    match change {
        CreateVpc(_) => {
            if matches!(s.get("enable_transitivity"), Some(Part::Bool(true)))
                && matches!(s.get("enable_routing"), Some(Part::Bool(false)))
            {
                return Err(ContractError::Combination);
            }
        }
        DeleteVpc(_, current, default) => {
            let item = vpc(s, current)?;
            confirmed(item.get(v2::VPC::IS_DEFAULT)?.required()? == default)?;
            confirmed(item.get(v2::VPC::PRIVATE_NETWORK_COUNT)?.required()? == 0)?;
        }
        EnableRouting(_, current) => {
            let item = vpc(s, current)?;
            confirmed(!item.get(v2::VPC::ROUTING_ENABLED)?.required()?)?;
        }
        EnableCustomRoutesPropagation(_, current) => {
            let item = vpc(s, current)?;
            confirmed(
                item.get(v2::VPC::ROUTING_ENABLED)?.required()?
                    && !item
                        .get(v2::VPC::CUSTOM_ROUTES_PROPAGATION_ENABLED)?
                        .required()?,
            )?;
        }
        CreatePrivateNetwork(_) => {
            if let Some(Part::Array(subnets)) = s.get("subnets") {
                validate_subnets(subnets)?;
            }
        }
        EnableDhcp(_, current) => {
            let pn = network(s, current, required(s, "private_network_id")?)?;
            confirmed(!pn.get(v2::PrivateNetwork::DHCP_ENABLED)?.required()?)?;
        }
        CreateConnector(_) => {
            if required(s, "vpc_id")? == required(s, "target_vpc_id")? {
                return Err(ContractError::Combination);
            }
        }
        EnableAccess(_) => {
            if !matches!(s.get("private_network_ids"), Some(Part::Array(ids)) if !ids.is_empty()) {
                return Err(ContractError::Missing);
            }
        }
        ReplaceAcl(_, default_accept, accept_rules) => {
            traffic::acl(s, default_accept, accept_rules)?
        }
        CreateRoute(_, parent, default) => traffic::route(s, parent, None, default)?,
        UpdateRoute(_, parent, current, default) | DeleteRoute(_, parent, current, default) => {
            traffic::route(s, parent, Some(current), default)?
        }
        CreateIngress(_, network, wide) => traffic::ingress(s, None, network, wide)?,
        UpdateIngress(_, old, network, wide) => traffic::ingress(s, Some(old), network, wide)?,
        BookIp(_, pn) => reservation::book(s, pn)?,
        AttachIp(_, current)
        | DetachIp(_, current)
        | MoveIp(_, current)
        | UpdateIp(_, current)
        | ReleaseIp(_, current) => reservation::change(s, current, op)?,
        ReleaseSet(_, items) => reservation::release(s, items)?,
        // Here the reviewed record binds all local inputs. Remote emptiness,
        // ownership, availability and dependencies still require a C13 decision.
        UpdateVpc(_)
        | UpdatePrivateNetwork(_)
        | DeletePrivateNetwork(_)
        | UpdateConnector(_)
        | DeleteConnector(_)
        | DisableAccess(_)
        | AddAccess(_)
        | RemoveAccess(_)
        | ReplaceAccess(_)
        | DeleteIngress(_) => {}
    }
    Ok(())
}

pub(super) fn required<'a>(s: Subject<'a>, name: &str) -> Result<&'a str> {
    s.get(name).ok_or(ContractError::Missing)?.text()
}

pub(super) fn object<'a>(part: &'a Part<'a>) -> Result<&'a [Assigned<'a>]> {
    match part {
        Part::Object(fields) => Ok(fields),
        _ => Err(ContractError::Value),
    }
}

pub(super) fn get<'a>(fields: &'a [Assigned<'a>], name: &str) -> Result<&'a Part<'a>> {
    input::find(fields, Location::Body, name).ok_or(ContractError::Missing)
}

pub(super) fn description(value: &str) -> Result<()> {
    bounded(value.len(), 1024)?;
    if value.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn confirmed(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(ContractError::Intent)
    }
}

pub(super) fn observed(value: Presence<Observed<'_>>, expected: &str) -> Result<()> {
    if !value.required()?.inspect(|v| v == expected)? {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn owner(
    s: Subject<'_>,
    project: Presence<Observed<'_>>,
    org: Option<Presence<Observed<'_>>>,
) -> Result<()> {
    observed(
        project,
        s.account().project().ok_or(ContractError::Scope)?.as_str(),
    )?;
    if let (Some(org), Some(expected)) = (org, s.account().organization()) {
        observed(org, expected.as_str())?;
    }
    Ok(())
}

pub(super) fn vpc<'a>(
    s: Subject<'_>,
    current: &'a ControlResponse<v2::GetVPC>,
) -> Result<View<'a, v2::VPC>> {
    use v2::VPC;
    let item = current.data()?;
    owner(
        s,
        item.get(VPC::PROJECT_ID)?,
        Some(item.get(VPC::ORGANIZATION_ID)?),
    )?;
    observed(item.get(VPC::REGION)?, region(s)?.as_str())?;
    if let Some(id) = s.get("vpc_id") {
        observed(item.get(VPC::ID)?, id.text()?)?;
    }
    Ok(item)
}

pub(super) fn network<'a>(
    s: Subject<'_>,
    current: &'a ControlResponse<v2::GetPrivateNetwork>,
    expected: &str,
) -> Result<View<'a, v2::PrivateNetwork>> {
    use v2::PrivateNetwork as P;
    let item = current.data()?;
    owner(
        s,
        item.get(P::PROJECT_ID)?,
        Some(item.get(P::ORGANIZATION_ID)?),
    )?;
    observed(item.get(P::REGION)?, region(s)?.as_str())?;
    observed(item.get(P::ID)?, expected)?;
    Ok(item)
}

pub(super) fn contains(
    pn: &View<'_, v2::PrivateNetwork>,
    v6: bool,
    addr: Option<core::net::IpAddr>,
) -> Result<()> {
    for entry in pn.get(v2::PrivateNetwork::SUBNETS)?.required()?.iter() {
        let subnet = entry?
            .get(v2::Subnet::SUBNET)?
            .required()?
            .inspect(Cidr::network)??;
        if subnet.ip.is_ipv6() == v6 && addr.is_none_or(|ip| subnet.usable(ip)) {
            return Ok(());
        }
    }
    Err(ContractError::Scope)
}

fn validate_subnets(items: &[Part<'_>]) -> Result<()> {
    bounded(items.len(), 64)?;
    for (i, entry) in items.iter().enumerate() {
        let subnet = Cidr::network(entry.text()?)?;
        subnet.private()?;
        for other in items.iter().take(i) {
            if subnet.overlaps(Cidr::network(other.text()?)?) {
                return Err(ContractError::Combination);
            }
        }
    }
    Ok(())
}
