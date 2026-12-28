use super::*;
use model::{Endpoint, PrivateNetwork};

mod result;
pub(super) use result::{list, ordered, preserved, removed, response};
type Endpoints<'a> = List<'a, Object<Endpoint>>;
const MAX: usize = 32;
const IPS: usize = 64;

fn ipv4(value: &str) -> Result<Ipv4Addr> {
    let addr = value
        .parse::<Ipv4Addr>()
        .map_err(|_| ContractError::Value)?;
    if addr.is_unspecified() || addr.is_broadcast() || addr.is_multicast() || addr.is_loopback() {
        return Err(ContractError::Value);
    }
    Ok(addr)
}

fn service_address(value: &str) -> Result<Ipv4Addr> {
    let (host, bits) = value.split_once('/').ok_or(ContractError::Value)?;
    if !(1..=32).contains(&scalar::parse_u32(bits)?) {
        return Err(ContractError::Value);
    }
    ipv4(host)
}

fn addresses(items: &[Part<'_>], size: u32) -> Result<()> {
    if items.len() > IPS || items.len() < usize::try_from(size).map_err(|_| ContractError::Limit)? {
        return Err(ContractError::Limit);
    }
    for (i, item) in items.iter().enumerate() {
        let ip = service_address(item.text()?)?;
        for earlier in items.iter().take(i) {
            if service_address(earlier.text()?)? == ip {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Target<'a> {
    Public,
    Private(&'a str, Option<&'a [Part<'a>]>),
}

impl<'a> Target<'a> {
    fn parse(fields: &'a [Assigned<'a>], size: u32) -> Result<Self> {
        match (
            field(fields, "public_network"),
            field(fields, "private_network"),
        ) {
            (Some(value), None) => {
                object(value)?;
                Ok(Self::Public)
            }
            (None, Some(private)) => {
                let private = object(private)?;
                let id = required(private, "id")?;
                let static_ips =
                    match (field(private, "service_ips"), field(private, "ipam_config")) {
                        (Some(part), None) => {
                            let ips = array(part)?;
                            addresses(ips, size)?;
                            Some(ips)
                        }
                        (None, Some(ipam)) => {
                            object(ipam)?;
                            None
                        }
                        _ => return Err(ContractError::Combination),
                    };
                Ok(Self::Private(id, static_ips))
            }
            _ => Err(ContractError::Combination),
        }
    }

    fn key(self) -> Option<&'a str> {
        match self {
            Self::Public => None,
            Self::Private(id, _) => Some(id),
        }
    }

    fn approve(self, evidence: &RedisReview<'_>) -> Result<()> {
        if matches!(self, Self::Public) {
            evidence.require(Effect::PublicEndpoint)?;
        }
        Ok(())
    }

    fn matches(self, entry: &View<'_, Endpoint>) -> Result<bool> {
        match (self.key(), entry.get(Endpoint::PRIVATE_NETWORK)?) {
            (Some(id), Presence::Value(network)) => network
                .get(PrivateNetwork::ID)?
                .required()?
                .inspect(|v| v == id),
            (None, _) => Ok(matches!(
                entry.get(Endpoint::PUBLIC_NETWORK)?,
                Presence::Value(_)
            )),
            _ => Ok(false),
        }
    }
}

fn selected(s: Subject<'_>) -> Result<&[Part<'_>]> {
    let specs = array(s.get("endpoints").ok_or(ContractError::Missing)?)?;
    if specs.len() > MAX {
        return Err(ContractError::Limit);
    }
    Ok(specs)
}

fn validate(specs: &[Part<'_>], evidence: &RedisReview<'_>, size: u32) -> Result<bool> {
    let mut public = false;
    for (i, entry) in specs.iter().enumerate() {
        let target = Target::parse(object(entry)?, size)?;
        target.approve(evidence)?;
        public |= matches!(target, Target::Public);
        for earlier in specs.iter().take(i) {
            if Target::parse(object(earlier)?, size)?.key() == target.key() {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(public)
}

pub(super) fn order(s: Subject<'_>, evidence: &RedisReview<'_>, size: u32) -> Result<bool> {
    if s.get("endpoints").is_none() || selected(s)?.is_empty() {
        // Omission and [] both provision a public endpoint on creation.
        evidence.require(Effect::PublicEndpoint)?;
        return Ok(true);
    }
    validate(selected(s)?, evidence, size)
}

fn find<'a>(list: &Endpoints<'a>, id: &str) -> Result<View<'a, Endpoint>> {
    for item in list.iter() {
        let item = item?;
        if item.get(Endpoint::ID)?.required()?.inspect(|v| v == id)? {
            return Ok(item);
        }
    }
    Err(ContractError::Scope)
}

fn ensure_new(target: Target<'_>, prior: &Endpoints<'_>, except: Option<&str>) -> Result<()> {
    for entry in prior.iter() {
        let old = entry?;
        if let Some(id) = except
            && old.get(Endpoint::ID)?.required()?.inspect(|s| s == id)?
        {
            continue;
        }
        if target.matches(&old)? {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

pub(super) fn request(
    s: Subject<'_>,
    op: &str,
    evidence: &RedisReview<'_>,
    old: &View<'_, Cluster>,
) -> Result<()> {
    let prior = old.get(Cluster::ENDPOINTS)?.required()?;
    let size = old.get(Cluster::CLUSTER_SIZE)?.required()?;
    if let Some(id) = s.path("endpoint_id") {
        let id = id.text()?;
        find(&prior, id)?;
        match op {
            "GetEndpoint" => return Ok(()),
            "DeleteEndpoint" => {
                if prior.len() == 1 {
                    evidence.require(Effect::Disconnect)?;
                }
                return Ok(());
            }
            "UpdateEndpoint" => {
                let target = Target::parse(s.fields, size)?;
                target.approve(evidence)?;
                if matches!(target, Target::Public) {
                    access::exposure(old, evidence)?;
                }
                return ensure_new(target, &prior, Some(id));
            }
            _ => return Err(ContractError::Route),
        }
    }
    let entries = selected(s)?;
    if validate(entries, evidence, size)? {
        access::exposure(old, evidence)?;
    }
    if op == "SetEndpoints" {
        evidence.require(Effect::ReplaceEndpoints)?;
        if entries.is_empty() {
            evidence.require(Effect::Disconnect)?;
        }
    } else {
        if entries.is_empty() {
            return Err(ContractError::Missing);
        }
        if entries.len().saturating_add(prior.len()) > MAX {
            return Err(ContractError::Limit);
        }
        for entry in entries {
            ensure_new(Target::parse(object(entry)?, size)?, &prior, None)?;
        }
    }
    Ok(())
}

pub(super) fn capacity(current: &View<'_, Cluster>, size: u32) -> Result<()> {
    let count = usize::try_from(size).map_err(|_| ContractError::Limit)?;
    for item in current.get(Cluster::ENDPOINTS)?.required()?.iter() {
        if let Presence::Value(net) = item?.get(Endpoint::PRIVATE_NETWORK)? {
            let mode = net.get(PrivateNetwork::PROVISIONING_MODE)?.required()?;
            if !mode.inspect(|v| v == "ipam")? {
                same(mode, "static")?;
                if net.get(PrivateNetwork::SERVICE_IPS)?.required()?.len() < count {
                    return Err(ContractError::Limit);
                }
            }
        }
    }
    Ok(())
}
