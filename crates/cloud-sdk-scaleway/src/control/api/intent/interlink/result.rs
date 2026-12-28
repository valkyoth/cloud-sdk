use super::*;

fn resource(s: Subject<'_>, item: &Value, kind: &str, path: &str, owned: bool) -> Result<()> {
    equal(item.required("region")?, region(s)?.as_str())?;
    check_account(s.account(), item)?;
    if owned {
        let project = s.account().project().ok_or(ContractError::Scope)?;
        equal(item.required("project_id")?, project.as_str())?;
        if let Some(org) = s.account().organization() {
            equal(item.required("organization_id")?, org.as_str())?;
        }
    }
    let id = item.required("id")?;
    if let Some(expected) = s.path(path) {
        echo(id, expected)?;
    }
    if let Some(srn) = item.get("srn")? {
        // The VPN API is regional, but gateway SRNs are zonal.
        let locality = if kind == "vpn-gateways" {
            Locality::Zonal(
                item.required("zone")?
                    .with_text(Zone::parse)?
                    .map_err(|_| ContractError::Value)?,
            )
        } else {
            s.destination.locality()
        };
        srn.with_text(|v| {
            let name = Srn::parse(v).map_err(|_| ContractError::Value)?;
            name.verify_scope(s.destination.service(), locality, None, kind)
                .map_err(|_| ContractError::Scope)?;
            equal(id, name.resource_id())
        })??;
    }
    let name = item.required("name")?;
    name.with_text(string)??;
    if let Some(value) = input::find(s.fields, Location::Body, "name") {
        echo(name, value)?;
    }
    Ok(())
}

pub(super) fn positive(item: &Value, key: &str) -> Result<u64> {
    let n = validation::unsigned(item.required(key)?)?;
    if n == 0 {
        return Err(ContractError::Value);
    }
    Ok(n)
}

fn rates(item: &Value, key: &str, capacity: u64) -> Result<()> {
    if let Some(bandwidths) = item.get(key)? {
        let values = bandwidths.array()?;
        if values.len() > 256 {
            return Err(ContractError::Limit);
        }
        for v in values {
            if !(1..=capacity).contains(&validation::unsigned(v)?) {
                return Err(ContractError::Value);
            }
        }
    }
    Ok(())
}

fn dedicated(s: Subject<'_>, item: &Value) -> Result<()> {
    resource(s, item, "dedicated-connections", "connection_id", true)?;
    let capacity = positive(item, "bandwidth_mbps")?;
    item.required("pop_id")?;
    item.required("status")?.with_text(string)??;
    for key in ["bandwidth_mbps", "pop_id", "status"] {
        selected(s, key, item, key)?;
    }
    rates(item, "available_link_bandwidths", capacity)?;
    if let Some(vlan) = item.get("vlan_range")? {
        let start = positive(vlan, "start")?;
        if !(start..=4094).contains(&positive(vlan, "end")?) {
            return Err(ContractError::Value);
        }
    }
    Ok(())
}

fn provider(s: Subject<'_>, item: &Value) -> Result<()> {
    let kind = text(s, "kind")?;
    match (optional(item, "partner")?, optional(item, "self")?) {
        (Some(partner), None) => {
            if s.get("connection_id").is_some()
                || s.get("vlan").is_some()
                || s.get("peer_asn").is_some()
                || kind == Some("self_hosted")
            {
                return Err(ContractError::Scope);
            }
            partner.required("partner_id")?;
            selected(s, "partner_id", partner, "partner_id")?;
            selected(s, "pairing_key", partner, "pairing_key")?;
            if let Some(key) = partner.get("pairing_key")? {
                key.with_text(string)??;
            }
            if matches!(kind, Some("l2_hosted" | "l3_hosted"))
                && partner.required("l3_connectivity")?.boolean()? != (kind == Some("l3_hosted"))
            {
                return Err(ContractError::Scope);
            }
        }
        (None, Some(own)) => {
            if s.get("partner_id").is_some()
                || s.get("pairing_key").is_some()
                || kind.is_some_and(|k| k != "self_hosted")
            {
                return Err(ContractError::Scope);
            }
            own.required("connection_id")?;
            selected(s, "connection_id", own, "connection_id")?;
        }
        _ => return Err(ContractError::Combination),
    }
    Ok(())
}

pub(super) fn propagation(s: Subject<'_>, op: &str, item: &Value, field: &str) -> Result<()> {
    let enabled = item.required(field)?.boolean()?;
    if op == "EnableRoutePropagation" && !enabled || op == "DisableRoutePropagation" && enabled {
        return Err(ContractError::Scope);
    }
    selected(s, "enable_route_propagation", item, field)?;
    selected(s, "route_propagation_enabled", item, field)
}

fn link(s: Subject<'_>, op: &str, item: &Value) -> Result<()> {
    resource(s, item, "links", "link_id", true)?;
    positive(item, "bandwidth_mbps")?;
    item.required("pop_id")?;
    item.required("status")?.with_text(string)??;
    provider(s, item)?;
    propagation(s, op, item, "enable_route_propagation")?;
    for key in [
        "pop_id",
        "bandwidth_mbps",
        "vlan",
        "vpc_id",
        "routing_policy_v4_id",
        "routing_policy_v6_id",
        "bgp_v4_status",
        "bgp_v6_status",
        "status",
    ] {
        selected(s, key, item, key)?;
    }
    if op == "DetachVpc" && optional(item, "vpc_id")?.is_some() {
        return Err(ContractError::Scope);
    }
    if let Some(vlan) = item.get("vlan")?
        && vlan.unsigned()? > 4094
    {
        return Err(ContractError::Value);
    }
    for key in ["peer_bgp_config", "scw_bgp_config"] {
        if let Some(config) = item.get(key)? {
            for (field, v6) in [("ipv4", false), ("ipv6", true)] {
                if let Some(ip) = config.get(field)? {
                    ip.with_text(|v| {
                        if v.contains('/') {
                            routing::split(v, v6).map(|_| ())
                        } else {
                            routing::ip(v, v6).map(|_| ())
                        }
                    })??;
                }
            }
        }
    }
    if let Some(peer) = s.get("peer_asn") {
        echo(item.required("peer_bgp_config")?.required("asn")?, peer)?;
    }
    let v4 = optional(item, "routing_policy_v4_id")?;
    let v6 = optional(item, "routing_policy_v6_id")?;
    if let (Some(a), Some(b)) = (v4, v6)
        && a.with_text(|v| equal(b, v).is_ok())?
    {
        return Err(ContractError::Combination);
    }
    if let Some(expected) = s.get("routing_policy_id") {
        let any = [v4, v6, optional(item, "routing_policy_id")?]
            .iter()
            .flatten()
            .any(|id| echo(id, expected).is_ok());
        if any == (op == "DetachRoutingPolicy") {
            return Err(ContractError::Scope);
        }
    }
    if op == "CreateLink"
        && (item.required("enable_route_propagation")?.boolean()?
            || v4.is_some() != s.get("routing_policy_v4_id").is_some()
            || v6.is_some() != s.get("routing_policy_v6_id").is_some()
            || optional(item, "vpc_id")?.is_some())
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn record(s: Subject<'_>, vpn: bool, op: &str, item: &Value) -> Result<()> {
    match op {
        "GetPartner" | "ListPartners" => {
            resource(s, item, "partners", "partner_id", false)?;
            selected(s, "l3_connectivity", item, "l3_connectivity")
        }
        "GetPop" | "ListPops" => {
            resource(s, item, "pops", "pop_id", false)?;
            rates(item, "available_link_bandwidths_mbps", u64::MAX)
        }
        "GetDedicatedConnection" | "ListDedicatedConnections" => dedicated(s, item),
        "GetRoutingPolicy"
        | "ListRoutingPolicies"
        | "UpdateRoutingPolicy"
        | "CreateRoutingPolicy" => {
            resource(s, item, "routing-policies", "routing_policy_id", true)?;
            routing::response(s, item)
        }
        "GetLink"
        | "ListLinks"
        | "CreateLink"
        | "DeleteLink"
        | "UpdateLink"
        | "AttachVpc"
        | "DetachVpc"
        | "AttachRoutingPolicy" => link(s, op, item),
        "SetRoutingPolicy"
        | "DetachRoutingPolicy"
        | "EnableRoutePropagation"
        | "DisableRoutePropagation"
            if !vpn =>
        {
            link(s, op, item)
        }
        "GetVpnGateway" | "ListVpnGateways" | "CreateVpnGateway" | "UpdateVpnGateway"
        | "DeleteVpnGateway" => {
            resource(s, item, "vpn-gateways", "gateway_id", true)?;
            tunnel::gateway(s, item)
        }
        "GetCustomerGateway"
        | "ListCustomerGateways"
        | "CreateCustomerGateway"
        | "UpdateCustomerGateway" => {
            resource(s, item, "customer-gateways", "gateway_id", true)?;
            tunnel::customer(s, item)
        }
        "ListVpnGatewayTypes" => tunnel::offer(s, item),
        "SetRoutingPolicy"
        | "DetachRoutingPolicy"
        | "EnableRoutePropagation"
        | "DisableRoutePropagation"
        | "GetConnection"
        | "ListConnections"
        | "CreateConnection"
        | "UpdateConnection"
        | "ChangeConnectionPsk"
        | "RenewConnectionPsk" => {
            resource(s, item, "connections", "connection_id", true)?;
            tunnel::connection(s, op, item)
        }
        _ => Err(ContractError::Route),
    }
}

pub(super) fn check(s: Subject<'_>, vpn: bool, op: &str, data: &Value) -> Result<()> {
    let list = match op {
        "ListLinks" => "links",
        "ListRoutingPolicies" => "routing_policies",
        "ListDedicatedConnections" | "ListConnections" => "connections",
        "ListPartners" => "partners",
        "ListPops" => "pops",
        "ListVpnGatewayTypes" => "gateway_types",
        "ListVpnGateways" | "ListCustomerGateways" => "gateways",
        "CreateConnection" | "ChangeConnectionPsk" | "RenewConnectionPsk" => {
            if let Some(key) = optional(data, "pre_shared_key")? {
                if op == "ChangeConnectionPsk" {
                    return Err(ContractError::Value);
                }
                key.with_text(string)??;
            }
            return record(s, vpn, op, data.required("connection")?);
        }
        _ => return record(s, vpn, op, data),
    };
    let values = data.required(list)?.array()?;
    if values.len() > 100 {
        return Err(ContractError::Limit);
    }
    for (i, item) in values.iter().enumerate() {
        record(s, vpn, op, item)?;
        let field = if list == "gateway_types" {
            "name"
        } else {
            "id"
        };
        item.required(field)?.with_text(|v| {
            for prev in values.iter().take(i) {
                if equal(prev.required(field)?, v).is_ok() {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        })??;
    }
    Ok(())
}
