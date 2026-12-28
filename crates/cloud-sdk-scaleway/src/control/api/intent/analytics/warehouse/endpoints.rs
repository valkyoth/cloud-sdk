use super::*;
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};
use core::net::IpAddr;

const ENDPOINTS: usize = 8;

fn endpoint(s: Subject<'_>, exposure: Exposure<'_>) -> Result<()> {
    match (s.get("public"), s.get("private_network")) {
        (Some(_), None) => confirm(exposure == Exposure::Public),
        (None, Some(private)) => {
            let Exposure::Private(expected) = exposure else {
                return Err(ContractError::Intent);
            };
            target(object(s, private)?, "private_network_id", expected)
        }
        _ => Err(ContractError::Combination),
    }
}

pub(super) fn provision(s: Subject<'_>, review: &[Exposure<'_>]) -> Result<()> {
    let endpoints = array(s, "endpoints")?;
    bound(endpoints.len(), ENDPOINTS)?;
    valid(!endpoints.is_empty())?;
    confirm(review.len() == endpoints.len())?;
    for (i, (part, expected)) in endpoints.iter().zip(review).enumerate() {
        if review.iter().take(i).any(|p| p == expected) {
            return Err(ContractError::Duplicate);
        }
        endpoint(object(s, part)?, *expected)?;
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, op: &str, review: Action<'_>) -> Result<()> {
    match (op, review) {
        ("CreateEndpoint", Action::CreateEndpoint(parent, exposure)) => {
            target(s, "deployment_id", parent.id)?;
            confirm(parent.state == State::Ready)?;
            endpoint(nested(s, "endpoint")?, exposure)
        }
        ("DeleteEndpoint", Action::DeleteEndpoint(parent, id)) => {
            confirm(matches!(parent.state, State::Ready | State::Stopped))?;
            target(s, "endpoint_id", id)
        }
        _ => Err(ContractError::Intent),
    }
}

fn addresses(details: &Value) -> Result<()> {
    if details.get("nodes")?.is_none() {
        return Ok(());
    }
    let nodes = response::collection(details, "nodes", "node_name", 256)?;
    for (i, row) in nodes.iter().enumerate() {
        row.required("node_name")?.with_text(label)??;
        let ip = row
            .required("ip_address")?
            .with_text(|v| v.parse::<IpAddr>())?
            .map_err(|_| ContractError::Value)?;
        valid(match ip {
            IpAddr::V4(v) => v.is_private(),
            IpAddr::V6(v) => v.is_unique_local(),
        })?;
        let pos = (
            response::number(row, "shard")?,
            response::number(row, "replica")?,
        );
        for previous in nodes.iter().take(i) {
            if previous
                .required("ip_address")?
                .with_text(|v| v.parse() == Ok(ip))?
                || pos
                    == (
                        response::number(previous, "shard")?,
                        response::number(previous, "replica")?,
                    )
            {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

fn services(data: &Value) -> Result<()> {
    if let Some(record) = response::present(data, "dns_record")? {
        record.with_text(|v| {
            if v.is_empty() {
                return Ok(());
            }
            let host = v.strip_suffix('.').unwrap_or(v);
            text(host, 253)?;
            valid(host.contains('.') && host.parse::<IpAddr>().is_err())?;
            EndpointIdentity::new(EndpointScheme::Https, host, 443, "/")
                .map_err(|_| ContractError::Value)?;
            Ok::<_, ContractError>(())
        })??;
    }
    if data.get("services")?.is_some() {
        for service in response::collection(data, "services", "protocol", 8)? {
            valid(
                service
                    .required("protocol")?
                    .with_text(|v| matches!(v, "tcp" | "https" | "mysql"))?,
            )?;
            valid((1..=65535).contains(&response::number(service, "port")?))?;
        }
    }
    Ok(())
}

fn returned<'a>(s: Subject<'_>, data: &'a Value) -> Result<Option<&'a Value>> {
    response::entity(s, data, "endpoints", "endpoint_id")?;
    services(data)?;
    match (
        response::present(data, "public")?,
        response::present(data, "private_network")?,
    ) {
        (Some(public), None) => {
            response::protected(public)?;
            Ok(None)
        }
        (None, Some(network)) => {
            response::protected(network)?;
            let key = network.required("private_network_id")?;
            key.with_text(id)??;
            addresses(network)?;
            Ok(Some(key))
        }
        _ => Err(ContractError::Combination),
    }
}

fn matches(exposure: Exposure<'_>, network: Option<&Value>) -> Result<bool> {
    Ok(match (exposure, network) {
        (Exposure::Public, None) => true,
        (Exposure::Private(id), Some(value)) => value.with_text(|v| v == id.as_str())?,
        _ => false,
    })
}

pub(super) fn created(s: Subject<'_>, data: &Value, review: Action<'_>) -> Result<()> {
    let Action::CreateEndpoint(_, exposure) = review else {
        return Err(ContractError::Intent);
    };
    scope(matches(exposure, returned(s, data)?)?)
}

pub(super) fn list(
    s: Subject<'_>,
    data: &Value,
    expected: Option<&[Exposure<'_>]>,
    ready: bool,
) -> Result<()> {
    if data.get("endpoints")?.is_none() {
        return if ready || expected.is_some() {
            Err(ContractError::Missing)
        } else {
            Ok(())
        };
    }
    let rows = response::collection(data, "endpoints", "id", ENDPOINTS)?;
    if let Some(items) = expected {
        scope(rows.len() == items.len())?;
    }
    for (i, row) in rows.iter().enumerate() {
        let network = returned(s, row)?;
        for prior in rows.iter().take(i) {
            let previous = response::present(prior, "private_network")?;
            if match (network, previous) {
                (None, None) => true,
                (Some(a), Some(b)) => response::same(a, b.required("private_network_id")?)?,
                _ => false,
            } {
                return Err(ContractError::Duplicate);
            }
        }
        if let Some(items) = expected {
            let mut found = false;
            for item in items {
                found |= matches(*item, network)?;
            }
            scope(found)?;
        }
    }
    Ok(())
}
