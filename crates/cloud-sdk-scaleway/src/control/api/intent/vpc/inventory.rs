use super::*;

pub(super) fn identity(s: Subject<'_>, kind: &str, item: &Value) -> Result<()> {
    check_account(s.account(), item)?;
    let id = item.required("id")?;
    id.with_text(uuid)??;
    equal(item.required("region")?, region(s)?.as_str())?;
    if kind != "routes" {
        item.required("project_id")?.with_text(uuid)??;
        if !matches!(kind, "ips" | "subnets") && s.account().organization().is_some() {
            item.required("organization_id")?.with_text(uuid)??;
        }
    }
    if kind != "vpcs" && kind != "ips" {
        item.required("vpc_id")?.with_text(uuid)??;
        field(s, item, "vpc_id")?;
    }
    if kind != "ips" {
        srn(item, kind, s.destination.locality())?;
    }
    if let Some(Part::Array(tags)) = s.query("tags") {
        let actual = item.required("tags")?.array()?;
        bounded(actual.len(), 256)?;
        if !actual
            .iter()
            .any(|tag| tags.iter().any(|filter| echo(tag, filter).is_ok()))
        {
            return Err(ContractError::Scope);
        }
    }
    substring(s, "name", item)
}

pub(super) fn srn(item: &Value, kind: &str, locality: Locality) -> Result<()> {
    if let Some(srn) = item.get("srn")? {
        srn.with_text(|name| {
            let resource = Srn::parse(name).map_err(|_| ContractError::Value)?;
            let product = if kind == "ips" { "ipam" } else { "vpc" };
            if resource.product() != product
                || resource.resource_type() != kind
                || resource.locality() != locality
                || resource.parent().is_some()
            {
                return Err(ContractError::Scope);
            }
            equal(item.required("id")?, resource.resource_id())
        })??;
    }
    Ok(())
}

pub(super) fn vpc(s: Subject<'_>, item: &Value) -> Result<()> {
    for name in [
        "is_default",
        "routing_enabled",
        "object_storage_private_access_enabled",
    ] {
        if s.query(name).is_some() {
            flag(s, name, item.required(name)?.boolean()?)?;
        }
    }
    Ok(())
}

pub(super) fn connector(s: Subject<'_>, item: &Value) -> Result<()> {
    let target = item.required("target_vpc_id")?;
    different(item.required("vpc_id")?, target)?;
    field(s, item, "target_vpc_id")?;
    field(s, item, "status")?;
    let status = item.required("status")?;
    if let Some(peer) = item.get("peer_info")? {
        equal(status, "peered")?;
        // Cross-project and cross-organization peering are supported. These
        // identifiers describe the peer, not the connector's account.
        peer.required("project_id")?.with_text(uuid)??;
        peer.required("organization_id")?.with_text(uuid)??;
    }
    Ok(())
}

pub(super) fn private_network(s: Subject<'_>, item: &Value) -> Result<()> {
    for (filter, name) in [
        ("dhcp_enabled", "dhcp_enabled"),
        (
            "object_storage_private_access_enabled",
            "has_object_storage_private_access",
        ),
    ] {
        if s.query(filter).is_some() {
            flag(s, filter, item.required(name)?.boolean()?)?;
        }
    }
    if let Some(list) = item.get("subnets")? {
        let subnets = list.array()?;
        bounded(subnets.len(), 64)?;
        for (i, current) in subnets.iter().enumerate() {
            subnet(s, current, Some(item))?;
            let network = current.required("subnet")?.with_text(Cidr::network)??;
            for other in subnets.iter().take(i) {
                different(current.required("id")?, other.required("id")?)?;
                if network.overlaps(other.required("subnet")?.with_text(Cidr::network)??) {
                    return Err(ContractError::Combination);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn subnet(s: Subject<'_>, item: &Value, parent: Option<&Value>) -> Result<()> {
    item.required("subnet")?.with_text(Cidr::network)??;
    item.required("private_network_id")?.with_text(uuid)??;
    if let Some(parent) = parent {
        check_account(s.account(), item)?;
        equal(item.required("region")?, region(s)?.as_str())?;
        srn(item, "subnets", s.destination.locality())?;
        for (outer, inner) in [
            ("id", "private_network_id"),
            ("project_id", "project_id"),
            ("vpc_id", "vpc_id"),
        ] {
            parent
                .required(outer)?
                .with_text(|v| equal(item.required(inner)?, v))??;
        }
    }
    Ok(())
}

pub(super) fn overlaps(s: Subject<'_>, items: &[Value]) -> Result<()> {
    for (i, item) in items.iter().enumerate() {
        echoes(s, item)?;
        let a = item.required("subnet_id")?;
        let b = item.required("target_subnet_id")?;
        different(a, b)?;
        let left = item.required("subnet")?.with_text(Cidr::network)??;
        let right = item.required("target_subnet")?.with_text(Cidr::network)??;
        if !left.overlaps(right) {
            return Err(ContractError::Combination);
        }
        for prev in items.iter().take(i) {
            let same_a = same(a, prev.required("subnet_id")?)?;
            let same_b = same(b, prev.required("target_subnet_id")?)?;
            if same_a && same_b {
                return Err(ContractError::Duplicate);
            }
            if (same_a && left != prev.required("subnet")?.with_text(Cidr::network)??)
                || (same_b
                    && right != prev.required("target_subnet")?.with_text(Cidr::network)??)
            {
                return Err(ContractError::Scope);
            }
        }
    }
    Ok(())
}
