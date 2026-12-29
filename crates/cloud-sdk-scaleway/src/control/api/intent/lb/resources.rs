//! Zonal resource identities, ownership, filters and parent associations.
use super::*;

pub(super) fn identity(s: Subject<'_>, v: &Value, kind: &str, path: &str) -> Result<()> {
    let key = if kind == "lb-types" { "name" } else { "id" };
    let id = v.required(key)?;
    if key == "id" {
        checked(id, uuid)?;
        if let Some(expected) = s.path(path) {
            echo(id, expected)?;
        }
    } else {
        checked(id, syntax::label)?;
    }
    location(s, v)?;
    check_account(s.account(), v)?;
    if kind == "ips" {
        reference(s, v, "ipam_ip_srn")?;
    }
    if let Some(srn) = v.get("srn")? {
        srn.with_text(|text| {
            let resource = Srn::parse(text).map_err(|_| ContractError::Value)?;
            resource
                .verify_scope(
                    s.destination.service(),
                    s.destination.locality(),
                    None,
                    kind,
                )
                .map_err(|_| ContractError::Scope)?;
            equal(id, resource.resource_id())
        })??;
    }
    Ok(())
}

fn location(s: Subject<'_>, item: &Value) -> Result<()> {
    let z = zone(s)?;
    if let Some(value) = item.get("zone")? {
        equal(value, z.as_str())?;
    }
    if let Some(value) = item.get("region")? {
        equal(value, z.region().as_str())?;
    }
    Ok(())
}

fn owner(s: Subject<'_>, v: &Value) -> Result<()> {
    for (field, bound) in [
        ("organization_id", s.account().organization().is_some()),
        ("project_id", s.account().project().is_some()),
    ] {
        if let Some(value) = v.get(field)? {
            checked(value, uuid)?;
        } else if bound {
            return Err(ContractError::Scope);
        }
    }
    check_account(s.account(), v)
}

fn tags(s: Subject<'_>, item: &Value) -> Result<()> {
    if let Some(Part::Array(filter)) = s.query("tags") {
        let tags = item.required("tags")?.array()?;
        limit(tags.len(), 256)?;
        if !tags
            .iter()
            .any(|tag| filter.iter().any(|f| echo(tag, f).is_ok()))
        {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

pub(super) fn ip_version(s: Subject<'_>, ip: IpAddr) -> Result<()> {
    match (s.query("ip_type").map(Part::text).transpose()?, ip) {
        (Some("ipv4"), IpAddr::V6(_)) | (Some("ipv6"), IpAddr::V4(_)) => Err(ContractError::Scope),
        _ => Ok(()),
    }
}

pub(super) fn ip(s: Subject<'_>, v: &Value) -> Result<()> {
    identity(s, v, "ips", "ip_id")?;
    owner(s, v)?;
    let address = v.required("ip_address")?.with_text(syntax::address)??;
    ip_version(s, address)?;
    if let Some(filter) = s.query("ip_address")
        && address != syntax::address(filter.text()?)?
    {
        return Err(ContractError::Scope);
    }
    optional_text(v, "lb_id", uuid)?;
    tags(s, v)
}

// A flexible IP and its IPAM allocation can have different IDs. Check each
// optional reference against its own service, locality and associated ID.
pub(super) fn reference(s: Subject<'_>, item: &Value, field: &str) -> Result<()> {
    let Some(value) = present(item, field)? else {
        return Ok(());
    };
    let z = zone(s)?;
    let (product, kind, id) = match field {
        "ip_srn" => ("ipam", "ips", "id"),
        "ipam_ip_srn" => ("ipam", "ips", "ipam_ip_id"),
        "private_network_srn" => ("vpc", "private-networks", "private_network_id"),
        _ => return Err(ContractError::Route),
    };
    value.with_text(|text| {
        let name = Srn::parse(text).map_err(|_| ContractError::Value)?;
        if name.product() != product
            || name.resource_type() != kind
            || name.parent().is_some()
            || ![Locality::Regional(z.region()), Locality::Zonal(z)].contains(&name.locality())
        {
            return Err(ContractError::Scope);
        }
        if let Some(expected) = present(item, id)? {
            equal(expected, name.resource_id())?;
        }
        Ok(())
    })?
}

pub(super) fn balancer(s: Subject<'_>, v: &Value) -> Result<()> {
    identity(s, v, "lbs", "lb_id")?;
    owner(s, v)?;
    let id = v.required("id")?;
    if let Some(Part::Array(filter)) = s.query("lb_ids")
        && !filter.iter().any(|f| echo(id, f).is_ok())
    {
        return Err(ContractError::Scope);
    }
    tags(s, v)?;
    checked(v.required("status")?, syntax::label)?;
    lb_fields(s, v, id)
}

fn lb_fields(s: Subject<'_>, v: &Value, id: &Value) -> Result<()> {
    for count in [
        "backend_count",
        "frontend_count",
        "private_network_count",
        "route_count",
    ] {
        if let Some(value) = v.get(count)? {
            value.unsigned()?;
        }
    }
    if let Some(sub) = v.get("subscriber")? {
        subscriber(s, sub)?;
    }
    for field in ["ip", "ipam_ips", "instances"] {
        if let Some(array) = v.get(field)? {
            let items = array.array()?;
            limit(items.len(), 256)?;
            for (i, item) in items.iter().enumerate() {
                checked(item.required("id")?, uuid)?;
                unique_id(prior(items, i)?, item, "id")?;
                if field == "ip" {
                    identity(s, item, "ips", "ip_id")?;
                    if let Some(parent) = present(item, "lb_id")? {
                        same(parent, id)?;
                    }
                }
                if field == "ipam_ips" {
                    reference(s, item, "ip_srn")?;
                }
                if field == "instances" {
                    location(s, item)?;
                    optional_text(item, "status", syntax::label)?;
                    optional_text(item, "ip_address", syntax::ip)?;
                } else {
                    checked(item.required("ip_address")?, syntax::ip)?;
                }
            }
        }
    }
    Ok(())
}

// Child payloads may contain an abbreviated LB. Require the parent relation
// on an LB-addressed operation, and verify any richer membership evidence.
pub(super) fn parent(s: Subject<'_>, v: &Value) -> Result<()> {
    if let Some(lb) = v.get("lb")? {
        identity(s, lb, "lbs", "lb_id")?;
        optional_text(lb, "status", syntax::label)?;
        lb_fields(s, lb, lb.required("id")?)?;
    } else if s.path("lb_id").is_some() {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn network(s: Subject<'_>, item: &Value) -> Result<()> {
    parent(s, item)?;
    checked(item.required("private_network_id")?, uuid)?;
    reference(s, item, "private_network_srn")?;
    checked(item.required("status")?, syntax::label)?;
    if let Some(ids) = item.get("ipam_ids")? {
        for id in ids.array()? {
            checked(id, uuid)?;
        }
    }
    if let Some(config) = present(item, "dhcp_config")? {
        optional_text(config, "ip_id", uuid)?;
    }
    if let Some(config) = present(item, "static_config")? {
        for ip in config.required("ip_address")?.array()? {
            checked(ip, syntax::subnet)?;
        }
    }
    Ok(())
}

pub(super) fn offer(s: Subject<'_>, item: &Value) -> Result<()> {
    identity(s, item, "lb-types", "")?;
    checked(item.required("stock_status")?, syntax::label)?;
    validation::unsigned(item.required("bandwidth")?)?;
    Ok(())
}

pub(super) fn subscriber(s: Subject<'_>, item: &Value) -> Result<()> {
    identity(s, item, "subscribers", "subscriber_id")?;
    if let Some(config) = present(item, "email_config")? {
        checked(config.required("email")?, syntax::email)?;
    }
    if let Some(config) = present(item, "webhook_config")? {
        checked(config.required("uri")?, syntax::webhook)?;
    }
    Ok(())
}

pub(super) fn failover(s: Subject<'_>, item: &Value) -> Result<()> {
    let ipam = item.required("ipam_id")?;
    checked(ipam, uuid)?;
    if let Some(id) = s.query("ipam_id") {
        echo(ipam, id)?;
    }
    let peers = item.required("lbs")?.array()?;
    limit(peers.len(), 256)?;
    let filter = s.query("lb_id");
    let mut matched = filter.is_none();
    let mut primary = false;
    for (i, peer) in peers.iter().enumerate() {
        let id = peer.required("lb_id")?;
        checked(id, uuid)?;
        unique_id(prior(peers, i)?, peer, "lb_id")?;
        let location = peer
            .required("lb_zone")?
            .with_text(Zone::parse)?
            .map_err(|_| ContractError::Value)?;
        if location.region() != zone(s)?.region() {
            return Err(ContractError::Scope);
        }
        if peer.required("active")?.boolean()? {
            if primary {
                return Err(ContractError::Combination);
            }
            primary = true;
        }
        matched |= filter.is_some_and(|f| echo(id, f).is_ok());
    }
    if !matched {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn stats(s: Subject<'_>, v: &Value) -> Result<()> {
    let backend = v.required("backend_id")?;
    checked(backend, uuid)?;
    if let Some(filter) = s.query("backend_id") {
        echo(backend, filter)?;
    }
    checked(v.required("instance_id")?, uuid)?;
    checked(v.required("ip")?, syntax::ip)?;
    checked(v.required("server_state")?, syntax::label)?;
    optional_text(v, "last_health_check_status", syntax::label)
}
