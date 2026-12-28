use super::*;
use RabbitMqAccess::{Private as Network, Public};
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};
use mq::{
    Deployment as D, Endpoint as E, EndpointPrivateNetworkDetails as Private,
    EndpointService as Service,
};

fn admit(account: AccountScope<'_>, access: RabbitMqAccess<'_>) -> Result<()> {
    if let Network {
        network,
        project,
        region,
        dhcp,
    } = access
    {
        uuid(network)?;
        if region != Region::FrPar || Some(project) != account.project() {
            return Err(ContractError::Scope);
        }
        confirm(dhcp)?;
    }
    Ok(())
}

fn matches_spec(s: Subject<'_>, access: RabbitMqAccess<'_>) -> Result<()> {
    admit(s.account(), access)?;
    match (s.get("public"), s.get("private_network"), access) {
        (Some(Part::Object(_)), None, Public) => Ok(()),
        (None, Some(part), Network { network, .. }) => {
            let child = object(s, part)?;
            confirm(required(child, "private_network_id")? == network)
        }
        _ => Err(ContractError::Combination),
    }
}

pub(super) fn order(s: Subject<'_>, approved: &[RabbitMqAccess<'_>]) -> Result<()> {
    let Some(Part::Array(items)) = s.get("endpoints") else {
        return Err(ContractError::Missing);
    };
    if items.is_empty() || items.len() > 2 {
        return Err(ContractError::Limit);
    }
    confirm(items.len() == approved.len())?;
    if let [a, b] = approved
        && matches!(a, Public) == matches!(b, Public)
    {
        return Err(ContractError::Duplicate);
    }
    for (item, access) in items.iter().zip(approved) {
        matches_spec(object(s, item)?, *access)?;
    }
    Ok(())
}

pub(super) fn add(s: Subject<'_>, current: &View<'_, D>, access: RabbitMqAccess<'_>) -> Result<()> {
    let spec = s.get("endpoint_spec").ok_or(ContractError::Missing)?;
    matches_spec(object(s, spec)?, access)?;
    let endpoints = current.get(D::ENDPOINTS)?.required()?;
    for entry in endpoints.iter() {
        let public = matches!(entry?.get(E::PUBLIC)?, Presence::Value(_));
        if public == matches!(access, Public) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn compare(
    account: AccountScope<'_>,
    endpoint: &View<'_, E>,
    access: RabbitMqAccess<'_>,
) -> Result<()> {
    admit(account, access)?;
    match access {
        Public => {
            endpoint.get(E::PUBLIC)?.required()?;
            Ok(())
        }
        Network { network, .. } => {
            let details = endpoint.get(E::PRIVATE_NETWORK)?.required()?;
            expect(details.get(Private::PRIVATE_NETWORK_ID)?, network)
        }
    }
}

pub(super) fn remove(
    account: AccountScope<'_>,
    current: &View<'_, D>,
    id: &str,
    access: RabbitMqAccess<'_>,
) -> Result<()> {
    let endpoints = current.get(D::ENDPOINTS)?.required()?;
    let mut matched = false;
    let mut alternative = false;
    for entry in endpoints.iter() {
        let entry = entry?;
        if entry.get(E::ID)?.required()?.inspect(|v| v == id)? {
            compare(account, &entry, access)?;
            matched = true;
        } else {
            alternative |= has_broker(&entry)?;
        }
    }
    confirm(matched && alternative)
}

pub(super) fn check(
    s: Subject<'_>,
    item: &Value,
    deployment: &str,
    approved: Option<&[RabbitMqAccess<'_>]>,
) -> Result<bool> {
    provenance(s, item, "endpoints", "id", None)?;
    if let Some(parent) = item.get("deployment_id")? {
        equal(parent, deployment)?;
    }
    let public = item.get("public")?.is_some_and(|v| v.kind() != Json::Null);
    let network = item
        .get("private_network")?
        .filter(|v| v.kind() != Json::Null);
    if public == network.is_some() {
        return Err(ContractError::Combination);
    }
    if let Some(network) = network {
        let actual = network.required("private_network_id")?;
        actual.with_text(uuid)??;
        if let Some(approved) = approved
            && !approved.iter().any(
                |access| matches!(access,Network {network,..} if equal(actual,network).is_ok()),
            )
        {
            return Err(ContractError::Scope);
        }
    } else if approved.is_some_and(|choices| !choices.contains(&Public)) {
        return Err(ContractError::Scope);
    }
    // A deprecated DNS record is never an alternative to a service URL.
    if let Some(dns) = item.get("dns_record")? {
        dns.with_text(|v| {
            if v.len() > 253
                || !v
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
            {
                return Err(ContractError::Value);
            }
            Ok(())
        })??;
    }
    if let Some(rows) = item.get("services")? {
        let services = rows.array()?;
        distinct(services, "name", 16)?;
        for service in services {
            service.required("name")?.with_text(|v| label(v, 64))??;
            let port = u16::try_from(service.required("port")?.unsigned()?)
                .map_err(|_| ContractError::Value)?;
            service.required("url")?.with_text(|v| address(v, port))??;
        }
    }
    Ok(public)
}

// The control schema returns service URLs, not broker credentials, vhosts
// or a redirect. Do not copy any of those into or out of an authority.
fn address(url: &str, port: u16) -> Result<()> {
    if url.len() > 512 || port == 0 {
        return Err(ContractError::Value);
    }
    let (scheme, tail) = url.split_once("://").ok_or(ContractError::Value)?;
    let (authority, default) = match scheme {
        "amqps" => (tail, 5671),
        "https" => (tail.strip_suffix('/').unwrap_or(tail), 443),
        // An observation can advertise a plaintext service. Never use it
        // for readiness, endpoint removal or a credential handoff.
        "amqp" => (tail, 5672),
        "http" => (tail.strip_suffix('/').unwrap_or(tail), 80),
        _ => return Err(ContractError::Value),
    };
    let (host, number) = match authority.split_once(':') {
        Some((host, digits)) => {
            if digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return Err(ContractError::Value);
            }
            (
                host,
                digits.parse::<u16>().map_err(|_| ContractError::Value)?,
            )
        }
        None => (authority, default),
    };
    // Only reuse the neutral canonical host/port validation, never construct
    // a transport from a discovered URL or reinterpret its scheme.
    EndpointIdentity::new(EndpointScheme::Https, host, number, "/")
        .map_err(|_| ContractError::Value)?;
    if !host
        .rsplit_once('.')
        .is_some_and(|(_, tld)| tld.bytes().all(|b| b.is_ascii_lowercase()))
        || host.split('.').any(|label| label.starts_with("xn--"))
    {
        return Err(ContractError::Value);
    }
    if number != port {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn has_broker(endpoint: &View<'_, E>) -> Result<bool> {
    if let Presence::Value(services) = endpoint.get(E::SERVICES)? {
        for service in services.iter() {
            if service?
                .get(Service::URL)?
                .required()?
                .inspect(|url| url.starts_with("amqps://"))?
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Independent expectation for an external client's service. Never construct
/// this from the same observation that is being checked.
#[derive(Clone, Copy)]
pub struct RabbitMqService<'a> {
    /// Intended account and project.
    pub account: AccountScope<'a>,
    /// Independently selected region.
    pub region: Region,
    /// Expected deployment UUID.
    pub deployment: &'a str,
    /// Expected endpoint UUID.
    pub endpoint: &'a str,
    /// Expected public or private access.
    pub access: RabbitMqAccess<'a>,
    /// Exact service name. Broker and management services are distinct.
    pub name: &'a str,
    /// Expected TLS port.
    pub port: u16,
    /// Exact independently trusted AMQPS or HTTPS URL, without credentials.
    pub url: &'a str,
}

impl View<'_, D> {
    /// Compare a ready deployment with the caller's independent expectation.
    /// This does not resolve a DNS name, connect, configure trust or return
    /// any credential. Use only the independently selected address.
    pub fn check_rabbitmq_service(&self, expected: RabbitMqService<'_>) -> Result<()> {
        if expected.region != Region::FrPar
            || !expected.url.starts_with("amqps://") && !expected.url.starts_with("https://")
        {
            return Err(ContractError::Scope);
        }
        request::observed(self, expected.account, expected.deployment)?;
        self.provisioned()?;
        let endpoints = self.get(D::ENDPOINTS)?.required()?;
        for entry in endpoints.iter() {
            let entry = entry?;
            if !entry
                .get(E::ID)?
                .required()?
                .inspect(|id| id == expected.endpoint)?
            {
                continue;
            }
            compare(expected.account, &entry, expected.access)?;
            let services = entry.get(E::SERVICES)?.required()?;
            for service in services.iter() {
                let service = service?;
                if service
                    .get(Service::NAME)?
                    .required()?
                    .inspect(|s| s == expected.name)?
                {
                    if service.get(Service::PORT)?.required()? != u32::from(expected.port) {
                        return Err(ContractError::Scope);
                    }
                    return expect(service.get(Service::URL)?, expected.url);
                }
            }
        }
        Err(ContractError::Scope)
    }
}

// Creation cannot reuse an old endpoint ID. A capacity or metadata change
// cannot silently add public access or move to a different Private Network.
pub(super) fn reconcile(
    current: &View<'_, D>,
    items: &[Value],
    adding: bool,
    ready: bool,
) -> Result<()> {
    let before = current.get(D::ENDPOINTS)?.required()?;
    if ready && !adding && before.len() != items.len() {
        return Err(ContractError::Scope);
    }
    for item in items {
        let id = item.required("id")?;
        let mut matched = false;
        for previous in before.iter() {
            let previous = previous?;
            if !previous
                .get(E::ID)?
                .required()?
                .inspect(|v| id.with_text(|s| s == v))??
            {
                continue;
            }
            if adding {
                return Err(ContractError::Scope);
            }
            matched = true;
            let previous_private = previous.get(E::PRIVATE_NETWORK)?;
            let returned = item
                .get("private_network")?
                .filter(|v| v.kind() != Json::Null);
            match (previous_private, returned) {
                (Presence::Value(network), Some(value)) => {
                    let actual = value.required("private_network_id")?;
                    network
                        .get(Private::PRIVATE_NETWORK_ID)?
                        .required()?
                        .inspect(|v| equal(actual, v))??;
                }
                (Presence::Null | Presence::Absent, None) => {}
                _ => return Err(ContractError::Scope),
            }
        }
        if !adding && !matched {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}
