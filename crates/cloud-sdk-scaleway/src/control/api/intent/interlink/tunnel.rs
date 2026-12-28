use super::result::{positive, propagation};
use super::*;

fn zone(s: Subject<'_>, value: &Value) -> Result<()> {
    let z = value.with_text(Zone::parse)?;
    if z.map_err(|_| ContractError::Value)?.region() != region(s)? {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn offer(s: Subject<'_>, item: &Value) -> Result<()> {
    equal(item.required("region")?, region(s)?.as_str())?;
    item.required("name")?.with_text(string)??;
    positive(item, "bandwidth")?;
    positive(item, "allowed_connections")?;
    let zones = item.required("zones")?.array()?;
    if zones.len() > 32 {
        return Err(ContractError::Limit);
    }
    for value in zones {
        zone(s, value)?;
    }
    Ok(())
}

fn connections(item: &Value) -> Result<()> {
    if let Some(ids) = item.get("connection_ids")? {
        let ids = ids.array()?;
        if ids.len() > 256 {
            return Err(ContractError::Limit);
        }
        for (i, v) in ids.iter().enumerate() {
            v.with_text(|v| {
                id(v)?;
                if ids.iter().take(i).any(|p| equal(p, v).is_ok()) {
                    return Err(ContractError::Duplicate);
                }
                Ok(())
            })??;
        }
    }
    Ok(())
}

pub(super) fn customer(s: Subject<'_>, item: &Value) -> Result<()> {
    remote_asn(positive(item, "asn")?.into())?;
    selected(s, "asn", item, "asn")?;
    let mut present = false;
    for (input, field, v6) in [
        ("ipv4_public", "public_ipv4", false),
        ("ipv6_public", "public_ipv6", true),
    ] {
        let actual = optional(item, field)?
            .map(|v| v.with_text(|v| vpn::public(v, v6)))
            .transpose()?
            .transpose()?;
        present |= actual.is_some();
        if let Some(expected) = text(s, input)?
            && actual != Some(vpn::public(expected, v6)?)
        {
            return Err(ContractError::Scope);
        }
    }
    if !present {
        return Err(ContractError::Missing);
    }
    connections(item)
}

pub(super) fn gateway(s: Subject<'_>, item: &Value) -> Result<()> {
    for key in ["status", "gateway_type"] {
        item.required(key)?.with_text(string)??;
    }
    item.required("private_network_id")?;
    zone(s, item.required("zone")?)?;
    for (field, key) in [
        ("statuses", "status"),
        ("gateway_types", "gateway_type"),
        ("private_network_ids", "private_network_id"),
    ] {
        selected(s, field, item, key)?;
    }
    for key in [
        "zone",
        "gateway_type",
        "private_network_id",
        "ipam_private_ipv4_id",
        "ipam_private_ipv6_id",
    ] {
        selected(s, key, item, key)?;
    }
    let tunnel = s.get("public_tunnel_config");
    let config = s
        .get("public_config")
        .or_else(|| nested(tunnel, "dual_ipv4v6_tunnel"));
    let public = item.get("public_config")?;
    if (tunnel.is_some() || config.is_some()) && public.is_none() {
        return Err(ContractError::Missing);
    }
    if let Some(public) = public {
        for (single, key, opposite) in [
            ("single_ipv4_tunnel", "ipam_ipv4_id", "single_ipv6_tunnel"),
            ("single_ipv6_tunnel", "ipam_ipv6_id", "single_ipv4_tunnel"),
        ] {
            let expected =
                nested(config, key).or_else(|| nested(nested(tunnel, single), "ipam_id"));
            if let Some(expected) = expected {
                echo(public.required(key)?, expected)?;
            }
            if nested(tunnel, opposite).is_some() && optional(public, key)?.is_some() {
                return Err(ContractError::Scope);
            }
        }
        let ids = [
            optional(public, "ipam_ipv4_id")?,
            optional(public, "ipam_ipv6_id")?,
            optional(item, "ipam_private_ipv4_id")?,
            optional(item, "ipam_private_ipv6_id")?,
        ];
        for (i, id) in ids.iter().enumerate() {
            if let Some(id) = id
                && id.with_text(|v| ids.iter().take(i).flatten().any(|p| equal(p, v).is_ok()))?
            {
                return Err(ContractError::Duplicate);
            }
        }
    }
    connections(item)
}

fn session<'a>(s: Subject<'_>, op: &str, item: &'a Value, ipv6: bool) -> Result<Option<&'a Value>> {
    let (field, config, key) = if ipv6 {
        ("bgp_session_ipv6", "bgp_config_ipv6", "routing_policy_v6")
    } else {
        ("bgp_session_ipv4", "bgp_config_ipv4", "routing_policy_v4")
    };
    let expected = nested(s.get(config), "routing_policy_id").or_else(|| s.get(key));
    let entry = item.get(field)?;
    let actual = entry
        .map(|v| v.get("routing_policy_id"))
        .transpose()?
        .flatten();
    if let Some(expected) = expected {
        if actual.is_some_and(|v| echo(v, expected).is_ok()) == (op == "DetachRoutingPolicy") {
            return Err(ContractError::Scope);
        }
    } else if op == "CreateConnection" && actual.is_some() {
        return Err(ContractError::Scope);
    }
    if let Some(session) = entry {
        match (session.get("private_ip")?, session.get("peer_private_ip")?) {
            (Some(local), Some(peer)) => {
                local.with_text(|a| peer.with_text(|b| vpn::bgp(a, b, ipv6)))???;
                for (field, v) in [("private_ip", local), ("peer_private_ip", peer)] {
                    if let Some(expected) = nested(s.get(config), field) {
                        echo(v, expected)?;
                    }
                }
            }
            (None, None) if actual.is_some() && nested(s.get(config), "private_ip").is_none() => {}
            _ => return Err(ContractError::Combination),
        }
    }
    Ok(actual)
}

fn proposals(s: Subject<'_>, item: &Value, key: &str) -> Result<()> {
    let submitted = match s.get(key) {
        Some(Part::Array(items)) => Some(items),
        _ => None,
    };
    let Some(list) = item.get(key)? else {
        return if submitted.is_none() {
            Ok(())
        } else {
            Err(ContractError::Missing)
        };
    };
    let list = list.array()?;
    if !(1..=32).contains(&list.len()) {
        return Err(ContractError::Limit);
    }
    if submitted.is_some_and(|p| p.len() != list.len()) {
        return Err(ContractError::Scope);
    }
    for (i, suite) in list.iter().enumerate() {
        suite.required("encryption")?;
        for field in ["encryption", "integrity", "dh_group"] {
            let actual = suite.get(field)?;
            if let Some(v) = actual {
                v.with_text(string)??;
            }
            if let Some(prop) = submitted {
                match (nested(prop.get(i), field), actual) {
                    (Some(part), Some(v)) => echo(v, part)?,
                    (None, None) => {}
                    _ => return Err(ContractError::Scope),
                }
            }
        }
    }
    Ok(())
}

pub(super) fn connection(s: Subject<'_>, op: &str, item: &Value) -> Result<()> {
    item.required("status")?.with_text(string)??;
    item.required("is_ipv6")?.boolean()?;
    let gateway = item.required("vpn_gateway_id")?;
    let customer = item.required("customer_gateway_id")?;
    if gateway.with_text(|v| equal(customer, v).is_ok())? || item.get("pre_shared_key")?.is_some() {
        return Err(ContractError::Combination);
    }
    for key in [
        "is_ipv6",
        "initiation_policy",
        "vpn_gateway_id",
        "customer_gateway_id",
        "secret_id",
        "secret_revision",
    ] {
        selected(s, key, item, key)?;
    }
    for (field, key) in [
        ("vpn_gateway_ids", "vpn_gateway_id"),
        ("customer_gateway_ids", "customer_gateway_id"),
        ("statuses", "status"),
    ] {
        selected(s, field, item, key)?;
    }
    propagation(s, op, item, "route_propagation_enabled")?;
    item.required("secret_id")?;
    positive(item, "secret_revision")?;
    for (key, field) in [("id", "secret_id"), ("revision", "secret_revision")] {
        if let Some(expected) = nested(s.get("secret"), key) {
            echo(item.required(field)?, expected)?;
        }
    }
    let v4 = session(s, op, item, false)?;
    let v6 = session(s, op, item, true)?;
    if let (Some(a), Some(b)) = (v4, v6)
        && a.with_text(|v| equal(b, v).is_ok())?
    {
        return Err(ContractError::Combination);
    }
    if let Some(Part::Array(ids)) = s.query("routing_policy_ids")
        && ![v4, v6]
            .iter()
            .flatten()
            .any(|v| ids.iter().any(|p| echo(v, p).is_ok()))
    {
        return Err(ContractError::Scope);
    }
    proposals(s, item, "ikev2_ciphers")?;
    proposals(s, item, "esp_ciphers")
}
