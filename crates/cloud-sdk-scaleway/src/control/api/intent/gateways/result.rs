use super::*;

fn zone(s: Subject<'_>, item: &Value) -> Result<()> {
    let Locality::Zonal(zone) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    equal(item.required("zone")?, zone.as_str())
}

pub(super) fn resource(s: Subject<'_>, item: &Value, kind: &str, key: &str) -> Result<()> {
    zone(s, item)?;
    check_account(s.account(), item)?;
    let id = item.required("id")?;
    if let Some(expected) = s.path(key) {
        echo(id, expected)?;
    }
    if let Some(srn) = item.get("srn")? {
        srn.with_text(|v| {
            let name = Srn::parse(v).map_err(|_| ContractError::Value)?;
            name.verify_scope(
                s.destination.service(),
                s.destination.locality(),
                None,
                kind,
            )
            .map_err(|_| ContractError::Scope)?;
            equal(id, name.resource_id())
        })??;
    }
    Ok(())
}

fn project(s: Subject<'_>, item: &Value) -> Result<()> {
    let project = s.account().project().ok_or(ContractError::Scope)?;
    equal(item.required("project_id")?, project.as_str())?;
    if let Some(org) = s.account().organization() {
        equal(item.required("organization_id")?, org.as_str())?;
    }
    Ok(())
}

fn optional<'a>(item: &'a Value, key: &str) -> Result<Option<&'a Value>> {
    Ok(item.get(key)?.filter(|v| v.kind() != Kind::Null))
}

fn network(s: Subject<'_>, item: &Value, parent: Option<&Value>) -> Result<()> {
    resource(s, item, "gateway-networks", "gateway_network_id")?;
    let gateway = item.required("gateway_id")?;
    item.required("private_network_id")?;
    item.required("status")?.with_text(string)??;
    let advertised = item.required("push_default_route")?.boolean()?;
    let masquerade = item.required("masquerade_enabled")?.boolean()?;
    if advertised && !masquerade {
        return Err(ContractError::Combination);
    }
    for key in [
        "dhcp",
        "dhcp_id",
        "dhcp_entries",
        "enable_dhcp",
        "static_address",
    ] {
        if item.get(key)?.is_some() {
            return Err(ContractError::Value);
        }
    }
    if let Some(parent) = parent {
        return parent.with_text(|id| equal(gateway, id))?;
    }
    for (field, key) in [
        ("gateway_ids", "gateway_id"),
        ("gateway_id", "gateway_id"),
        ("private_network_ids", "private_network_id"),
        ("private_network_id", "private_network_id"),
        ("ipam_ip_id", "ipam_ip_id"),
        ("status", "status"),
        ("masquerade_enabled", "masquerade_enabled"),
        ("enable_masquerade", "masquerade_enabled"),
        ("push_default_route", "push_default_route"),
    ] {
        selected(s, field, item, key)?;
    }
    Ok(())
}

fn ip(s: Subject<'_>, item: &Value, parent: Option<&Value>) -> Result<()> {
    resource(s, item, "ips", "ip_id")?;
    project(s, item)?;
    item.required("address")?.with_text(ipv4)??;
    let gateway = optional(item, "gateway_id")?;
    if let Some(parent) = parent {
        if let Some(id) = gateway {
            parent.with_text(|v| equal(id, v))??;
        }
        return selected(s, "ip_id", item, "id");
    }
    if let Some(Part::Bool(free)) = s.query("is_free")
        && *free != gateway.is_none()
    {
        return Err(ContractError::Scope);
    }
    for key in ["gateway_id", "reverse"] {
        if let Some(expected) = input::find(s.fields, Location::Body, key) {
            let actual = optional(item, key)?;
            if expected.text()?.is_empty() {
                if let Some(value) = actual {
                    equal(value, "")?;
                }
            } else {
                echo(actual.ok_or(ContractError::Missing)?, expected)?;
            }
        }
    }
    Ok(())
}

fn gateway(s: Subject<'_>, item: &Value) -> Result<()> {
    resource(s, item, "gateways", "gateway_id")?;
    project(s, item)?;
    for key in ["type", "status", "name"] {
        item.required(key)?.with_text(string)??;
    }
    if item
        .get("is_legacy")?
        .is_some_and(|v| v.boolean() == Ok(true))
        && !matches!(s.query("include_legacy"), Some(Part::Bool(true)))
    {
        return Err(ContractError::Scope);
    }
    if let Some(name) = input::find(s.fields, Location::Body, "name") {
        echo(item.required("name")?, name)?;
    }
    for (field, key) in [
        ("type", "type"),
        ("types", "type"),
        ("status", "status"),
        ("enable_smtp", "smtp_enabled"),
        ("enable_bastion", "bastion_enabled"),
        ("bastion_port", "bastion_port"),
        ("routing_type", "routing_type"),
    ] {
        selected(s, field, item, key)?;
    }
    if let Some(port) = item.get("bastion_port")? {
        let n = port.unsigned()?;
        if n != 61000
            && !(1024..=59999).contains(&n)
            && (n != 0
                || item
                    .get("bastion_enabled")?
                    .is_some_and(|v| v.boolean() == Ok(true)))
        {
            return Err(ContractError::Value);
        }
    }
    if let Some(ranges) = item.get("bastion_allowed_ips")? {
        bastion::validate(ranges.array()?)?;
    }
    let id = item.required("id")?;
    if let Some(address) = item.get("ipv4")? {
        ip(s, address, Some(id))?;
    }
    let mut matched = s.query("private_network_ids").is_none();
    if let Some(children) = item.get("gateway_networks")? {
        for child in children.array()? {
            network(s, child, Some(id))?;
            matched |= selected(s, "private_network_ids", child, "private_network_id").is_ok();
        }
    }
    if !matched {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn check(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        "ListGatewayTypes" => {
            let types = data.required("types")?.array()?;
            if types.len() > 256 {
                return Err(ContractError::Limit);
            }
            for item in types {
                zone(s, item)?;
                item.required("name")?.with_text(string)??;
                if validation::unsigned(item.required("bandwidth")?)? == 0 {
                    return Err(ContractError::Value);
                }
            }
        }
        "ListGateways" => {
            for item in data.required("gateways")?.array()? {
                gateway(s, item)?;
            }
        }
        "GetGateway" | "CreateGateway" | "UpdateGateway" | "DeleteGateway" | "RefreshSSHKeys"
        | "UpgradeGateway" => gateway(s, data)?,
        "ListGatewayNetworks" => {
            for item in data.required("gateway_networks")?.array()? {
                network(s, item, None)?;
            }
        }
        "GetGatewayNetwork"
        | "CreateGatewayNetwork"
        | "UpdateGatewayNetwork"
        | "DeleteGatewayNetwork" => network(s, data, None)?,
        "ListIPs" => {
            for item in data.required("ips")?.array()? {
                ip(s, item, None)?;
            }
        }
        "GetIP" | "CreateIP" | "UpdateIP" => ip(s, data, None)?,
        "SetBastionAllowedIPs" | "AddBastionAllowedIPs" => bastion::response(s, data)?,
        "GetPatRule" | "UpdatePatRule" | "CreatePatRule" | "ListPatRules" | "SetPatRules" => {
            pat::check(s, op, data)?
        }
        _ => return Err(ContractError::Route),
    }
    Ok(())
}
