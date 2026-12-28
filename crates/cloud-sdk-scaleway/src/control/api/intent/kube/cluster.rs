use super::*;
use core::net::Ipv4Addr;

fn digits(value: &str) -> Result<u32> {
    if value.is_empty()
        || value.len() > 10
        || value.len() > 1 && value.starts_with('0')
        || !value.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(ContractError::Value);
    }
    value.parse().map_err(|_| ContractError::Value)
}

pub(super) fn version(value: &str) -> Result<(u32, u32, u32)> {
    let mut parts = value.split('.');
    let mut next = || digits(parts.next().ok_or(ContractError::Value)?);
    let release = (next()?, next()?, next()?);
    if parts.next().is_some() || release.0 != 1 {
        return Err(ContractError::Value);
    }
    Ok(release)
}

pub(super) fn upgrade(from: &str, to: &str, cluster: bool) -> Result<()> {
    let old = version(from)?;
    let new = version(to)?;
    if new <= old || cluster && new.1 > old.1.saturating_add(1) {
        return Err(ContractError::Combination);
    }
    Ok(())
}

pub(super) fn kosmos(name: &str) -> Result<bool> {
    match name {
        "kapsule" | "kapsule-dedicated-4" | "kapsule-dedicated-8" | "kapsule-dedicated-16" => {
            Ok(false)
        }
        "multicloud"
        | "multicloud-dedicated-4"
        | "multicloud-dedicated-8"
        | "multicloud-dedicated-16" => Ok(true),
        _ => Err(ContractError::Value),
    }
}

fn compatible(name: &str, cni: &str) -> Result<()> {
    match (kosmos(name)?, cni) {
        (false, "calico" | "cilium" | "cilium_native") | (true, "kilo") | (_, "none") => Ok(()),
        _ => Err(ContractError::Combination),
    }
}

pub(super) fn offer<'a>(r: &KubeReview<'a>) -> Result<&'a str> {
    let name = r.offer.ok_or(ContractError::Intent)?;
    kosmos(name)?;
    if !(1..=500).contains(&r.capacity) || r.reserved > r.capacity {
        return Err(ContractError::Limit);
    }
    Ok(name)
}

pub(super) fn release<'a>(r: &KubeReview<'a>) -> Result<&'a str> {
    let version_name = r.version.ok_or(ContractError::Intent)?;
    version(version_name)?;
    let cni = r.cni.ok_or(ContractError::Intent)?;
    if !matches!(cni, "none" | "calico" | "cilium" | "cilium_native" | "kilo") {
        return Err(ContractError::Value);
    }
    if cni == "none" && !r.ticket {
        return Err(ContractError::Intent);
    }
    if let Some(name) = r.offer {
        compatible(name, cni)?;
    }
    Ok(version_name)
}

// Inclusive endpoints let containment and overlap use the same representation.
type Block = (u32, u32);

pub(super) fn cidr(value: &str, limit: u32) -> Result<Block> {
    let (base, length) = value.split_once('/').ok_or(ContractError::Value)?;
    let prefix = digits(length)?;
    if prefix > limit {
        return Err(ContractError::Value);
    }
    let start = u32::from(base.parse::<Ipv4Addr>().map_err(|_| ContractError::Value)?);
    let hosts = u32::MAX.checked_shr(prefix).unwrap_or_default();
    if start & hosts != 0 {
        return Err(ContractError::Value);
    }
    Ok((start, start | hosts))
}

pub(super) fn subnet(value: &str, limit: u32) -> Result<Block> {
    let range = cidr(value, limit)?;
    for network in [
        "10.0.0.0/8",
        "172.16.0.0/12",
        "192.168.0.0/16",
        "100.64.0.0/10",
    ] {
        let (first, last) = cidr(network, 32)?;
        if range.0 >= first && range.1 <= last {
            return Ok(range);
        }
    }
    Err(ContractError::Value)
}

pub(super) fn dns(value: &str) -> Result<u32> {
    value
        .parse::<Ipv4Addr>()
        .map(u32::from)
        .map_err(|_| ContractError::Value)
}

pub(super) fn networks(
    pods: Option<Block>,
    services: Option<Block>,
    address: Option<u32>,
) -> Result<()> {
    if let (Some((a, b)), Some((c, d))) = (pods, services)
        && a <= d
        && c <= b
    {
        return Err(ContractError::Combination);
    }
    if let Some(ip) = address
        && !services.is_some_and(|(first, last)| first < ip && ip < last)
    {
        return Err(ContractError::Combination);
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, op: &str, r: &KubeReview<'_>) -> Result<()> {
    match op {
        "CreateCluster" => {
            let name = offer(r)?;
            if kosmos(name)? && r.network.is_some() {
                return Err(ContractError::Combination);
            }
            if Some(name) != text(s, "type")?
                || Some(release(r)?) != text(s, "version")?
                || r.cni != text(s, "cni")?
                || r.network.map(ResourceId::as_str) != text(s, "private_network_id")?
            {
                return Err(ContractError::Scope);
            }
            if !kosmos(name)? && r.network.is_none() {
                return Err(ContractError::Missing);
            }
            networks(
                text(s, "pod_cidr")?.map(|v| subnet(v, 16)).transpose()?,
                text(s, "service_cidr")?
                    .map(|v| subnet(v, 24))
                    .transpose()?,
                text(s, "service_dns_ip")?.map(dns).transpose()?,
            )?;
            config::request(s, r, true)?;
            pool::request(s, op, r)?;
        }
        "UpdateCluster" => config::request(s, r, false)?,
        "SetClusterType" => {
            if Some(offer(r)?) != text(s, "type")? {
                return Err(ContractError::Scope);
            }
            release(r)?;
        }
        "UpgradeCluster" | "UpgradePool" => {
            let target = release(r)?;
            if Some(target) != text(s, "version")? {
                return Err(ContractError::Scope);
            }
            upgrade(
                r.current.ok_or(ContractError::Intent)?,
                target,
                op == "UpgradeCluster",
            )?;
            if op == "UpgradePool" || r.upgrade_pools {
                pool::request(s, op, r)?;
            }
        }
        _ => return Err(ContractError::Route),
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, op: &str, item: &Value) -> Result<()> {
    for key in ["name", "type", "status"] {
        item.required(key)?.with_text(string)??;
    }
    let release = item.required("version")?;
    release.with_text(version)??;
    let cni = item.required("cni")?;
    item.required("type")?
        .with_text(|name| cni.with_text(|v| compatible(name, v)))???;
    let project = item.required("project_id")?;
    let org = item.required("organization_id")?;
    if let Some(expected) = s.account().project() {
        equal(project, expected.as_str())?;
    }
    if let Some(expected) = s.account().organization() {
        equal(org, expected.as_str())?;
    }
    if let Some(url) = item.get("cluster_url")? {
        url.with_text(|v| {
            if v.is_empty() {
                return Ok(());
            }
            config::https(v)
        })??;
    }
    for key in ["iam_nodes_group_id", "iam_control_plane_application_id"] {
        if let Some(value) = item.get(key)? {
            value.with_text(|v| if v.is_empty() { Ok(()) } else { id(v) })??;
        }
    }
    if let Some(value) = optional(item, "private_network_id")? {
        value.with_text(id)??;
    }
    let block = |key, limit| -> Result<_> {
        item.get(key)?
            .map(|v| v.with_text(|v| subnet(v, limit)))
            .transpose()?
            .transpose()
    };
    networks(
        block("pod_cidr", 16)?,
        block("service_cidr", 24)?,
        item.get("service_dns_ip")?
            .map(|v| v.with_text(dns))
            .transpose()?
            .transpose()?,
    )?;
    config::response(s, item)?;
    for key in [
        "type",
        "cni",
        "status",
        "private_network_id",
        "pod_cidr",
        "service_cidr",
        "service_dns_ip",
    ] {
        selected(s, key, item, key)?;
    }
    if matches!(op, "SetClusterType" | "UpgradeCluster") {
        let r = review(s)?;
        equal(cni, r.cni.ok_or(ContractError::Intent)?)?;
        if let Some(name) = r.offer {
            equal(item.required("type")?, name)?;
        }
        if op == "SetClusterType" {
            equal(release, r.version.ok_or(ContractError::Intent)?)?;
        }
    }
    if op == "UpgradeCluster" {
        return result::upgrade(s, item, "updating");
    }
    if let Some(prefix) = s.query("version") {
        let expected = prefix.text()?;
        if !release.with_text(|v| v.starts_with(expected))? {
            return Err(ContractError::Scope);
        }
        return Ok(());
    }
    selected(s, "version", item, "version")
}
