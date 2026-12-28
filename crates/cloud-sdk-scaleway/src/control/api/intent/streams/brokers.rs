use super::*;
use StreamAction::*;

fn number(s: Subject<'_>, key: &str) -> Result<u64> {
    u64::try_from(s.get(key).ok_or(ContractError::Missing)?.integer()?)
        .map_err(|_| ContractError::Value)
}

fn login(s: Subject<'_>, key: &str, username: &str) -> Result<()> {
    networks::dns(required(s, key)?)?;
    bind(s, key, username)?;
    let password = required(s, "password")?;
    label(password, 1024)?;
    if password.len() < 12 {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, op: &str, action: StreamAction<'_>) -> Result<()> {
    if let Some(name) = text(s, "name")? {
        if op == "ListUsers" {
            networks::dns(name)?;
        } else {
            capacity::name(name)?;
        }
    }
    if let Some(Part::Array(tags)) = s.get("tags") {
        if tags.len() > 128 {
            return Err(ContractError::Limit);
        }
        for (i, p) in tags.iter().enumerate() {
            let tag = p.text()?;
            label(tag, 255)?;
            if tags.iter().take(i).any(|p| p.text() == Ok(tag)) {
                return Err(ContractError::Duplicate);
            }
        }
    }
    match (op, action) {
        ("ListClusters", Inventory) => Ok(()),
        ("GetCluster" | "ListUsers" | "GetClusterCertificateAuthority", KafkaCluster(cluster))
        | ("DeleteCluster", DestroyKafka(cluster))
        | ("RenewClusterCertificateAuthority", RenewAuthority(cluster)) => {
            bind(s, "cluster_id", cluster.as_str())
        }
        ("UpdateUser", RotatePassword { cluster, username }) => {
            bind(s, "cluster_id", cluster.as_str())?;
            login(s, "username", username)
        }
        ("CreateEndpoint", Attach { cluster, network }) => {
            bind(s, "cluster_id", cluster.as_str())?;
            networks::spec(s, s.get("endpoint").ok_or(ContractError::Missing)?, network)
        }
        (
            "DeleteEndpoint",
            Detach {
                cluster,
                endpoint,
                observed,
                disconnect,
            },
        ) => {
            bind(s, "endpoint_id", endpoint.as_str())?;
            lifecycle::ready(s, cluster, observed)?;
            let list = observed.get(k::Cluster::ENDPOINTS)?.required()?;
            let mut found = false;
            for entry in list.iter() {
                if entry?
                    .get(k::Endpoint::ID)?
                    .required()?
                    .inspect(|v| v == endpoint.as_str())?
                {
                    found = true;
                    break;
                }
            }
            if !found || cluster == endpoint {
                return Err(ContractError::Scope);
            }
            if (list.len() == 1) != disconnect {
                return Err(ContractError::Intent);
            }
            Ok(())
        }
        ("CreateCluster", CreateKafka { name, user, plan }) => {
            bind(s, "name", name)?;
            login(s, "user_name", user)?;
            plan.total_bytes()?;
            networks::plan(s, plan, true)?;
            bind(s, "version", plan.version)?;
            bind(s, "node_type", plan.node_type)?;
            let volume = object(s, s.get("volume").ok_or(ContractError::Missing)?)?;
            bind(volume, "type", plan.volume_type)?;
            if number(volume, "size_bytes")? != plan.bytes_per_broker
                || number(s, "node_amount")? != u64::from(plan.brokers)
            {
                return Err(ContractError::Scope);
            }
            match (s.get("multi_az"), s.get("mono_az"), plan.placement) {
                (Some(Part::Object(_)), None, KafkaPlacement::Multi) => Ok(()),
                (None, Some(p), KafkaPlacement::Single(zone)) => {
                    bind(object(s, p)?, "zone", zone.as_str())
                }
                (None, None, _) => Err(ContractError::Missing),
                _ => Err(ContractError::Scope),
            }
        }
        (
            "UpdateCluster",
            ChangeKafka {
                cluster,
                observed,
                plan,
            },
        ) => {
            bind(s, "cluster_id", cluster.as_str())?;
            networks::plan(s, plan, false)?;
            lifecycle::ready(s, cluster, observed)?;
            // Check immutable properties first. A pending result here means
            // the requested version or capacity has not yet been applied.
            KafkaState::rollout(
                s.account().project().ok_or(ContractError::Scope)?,
                cluster,
                plan,
                observed,
            )?;
            let old = observed
                .get(k::Cluster::VERSION)?
                .required()?
                .inspect(capacity::version)??;
            let current_bytes = observed
                .get(k::Cluster::VOLUME)?
                .required()?
                .get(k::Volume::SIZE_BYTES)?
                .required()?;
            let new = capacity::version(plan.version)?;
            if s.get("version").is_some() {
                bind(s, "version", plan.version)?;
                if new <= old {
                    return Err(ContractError::Combination);
                }
            } else if new != old {
                return Err(ContractError::Scope);
            }
            if current_bytes == 0 {
                return Err(ContractError::Value);
            }
            if s.get("volume_size_bytes").is_some() {
                if number(s, "volume_size_bytes")? != plan.bytes_per_broker {
                    return Err(ContractError::Scope);
                }
                if plan.bytes_per_broker <= current_bytes {
                    return Err(ContractError::Combination);
                }
            } else if current_bytes != plan.bytes_per_broker {
                return Err(ContractError::Scope);
            }
            Ok(())
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn response(
    s: Subject<'_>,
    op: &str,
    data: &Value,
    choice: StreamAction<'_>,
) -> Result<()> {
    match op {
        "ListClusters" => page(data, "clusters", "id", |item| cluster(s, item, choice)),
        "CreateCluster" | "GetCluster" | "DeleteCluster" | "UpdateCluster" => {
            cluster(s, data, choice)
        }
        "ListUsers" => page(data, "users", "username", |item| user(s, item)),
        "UpdateUser" => user(s, data),
        "GetClusterCertificateAuthority" => files::authority(data),
        "CreateEndpoint" => {
            let Attach { network, .. } = choice else {
                return Err(ContractError::Intent);
            };
            networks::endpoint(s, data, &[network], false)
        }
        // Empty 204 operations never go through the JSON decoder.
        _ => Err(ContractError::Route),
    }
}

fn user(s: Subject<'_>, item: &Value) -> Result<()> {
    let parent = required(s, "cluster_id")?;
    kafka_identity(s, item, "users", "username", Some(parent))?;
    equal(item.required("cluster_id")?, parent)?;
    let user = item.required("username")?;
    user.with_text(networks::dns)??;
    if let Some(expected) = s.get("username") {
        echo(user, expected)?;
    }
    if let Some(name) = text(s, "name")?
        && !user.with_text(|v| v.contains(name))?
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn properties(s: Subject<'_>, item: &Value) -> Result<()> {
    let name = item.required("name")?;
    name.with_text(capacity::name)??;
    if let Some(expected) = text(s, "name")? {
        if s.query("name").is_some() {
            if !name.with_text(|v| v.contains(expected))? {
                return Err(ContractError::Scope);
            }
        } else {
            equal(name, expected)?;
        }
    }
    if let Some(v) = item.get("settings")? {
        catalog::check_settings(v, false)?;
    }
    let tags = match item.get("tags")? {
        Some(values) => values.array()?,
        None if s.get("tags").is_none() => return Ok(()),
        None => return Err(ContractError::Missing),
    };
    if tags.len() > 128 {
        return Err(ContractError::Limit);
    }
    for (i, t) in tags.iter().enumerate() {
        t.with_text(|v| {
            label(v, 255)?;
            if tags.iter().take(i).any(|p| equal(p, v).is_ok()) {
                return Err(ContractError::Duplicate);
            }
            Ok(())
        })??;
    }
    if let Some(Part::Array(wanted)) = s.get("tags")
        && (s.query("tags").is_none() && tags.len() != wanted.len()
            || wanted
                .iter()
                .any(|tag| !tags.iter().any(|v| echo(v, tag).is_ok())))
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn placement(item: &Value) -> Result<KafkaPlacement> {
    match (optional(item, "multi_az")?, optional(item, "mono_az")?) {
        (Some(_), None) => Ok(KafkaPlacement::Multi),
        (None, Some(az)) => {
            let zone = az
                .required("zone")?
                .with_text(Zone::parse)?
                .map_err(|_| ContractError::Value)?;
            Ok(KafkaPlacement::Single(zone))
        }
        _ => Err(ContractError::Combination),
    }
}

fn cluster(s: Subject<'_>, item: &Value, choice: StreamAction<'_>) -> Result<()> {
    kafka_identity(s, item, "clusters", "id", None)?;
    if let Some(value) = s.path("cluster_id") {
        echo(item.required("id")?, value)?;
    }
    item.required("project_id")?;
    item.required("organization_id")?;
    properties(s, item)?;
    let status = item.required("status")?;
    status.with_text(|v| label(v, 64))??;
    let pending =
        status.with_text(|v| matches!(v, "creating" | "configuring" | "upgrading" | "deleting"))?;
    let nodes = u32::try_from(item.required("node_amount")?.unsigned()?)
        .map_err(|_| ContractError::Value)?;
    let topology = placement(item)?;
    capacity::topology(nodes, topology, region(s)?)?;
    let node_type = item.required("node_type")?;
    node_type.with_text(capacity::name)??;
    let version = item.required("version")?;
    version.with_text(capacity::version)??;
    let volume = item.required("volume")?;
    let disk = volume.required("type")?;
    disk.with_text(capacity::storage_kind)??;
    let size = validation::unsigned(volume.required("size_bytes")?)?;
    if size == 0 || size.checked_mul(u64::from(nodes)).is_none() {
        return Err(ContractError::Limit);
    }

    let plan = match choice {
        CreateKafka { plan, .. } | ChangeKafka { plan, .. } => Some(plan),
        _ => None,
    };
    if let Some(plan) = plan {
        equal(node_type, plan.node_type)?;
        equal(disk, plan.volume_type)?;
        if topology != plan.placement || nodes != plan.brokers {
            return Err(ContractError::Scope);
        }
        let transition = status.with_text(|v| matches!(v, "configuring" | "upgrading"))?;
        if let ChangeKafka { observed, .. } = choice
            && transition
        {
            let before = observed.get(k::Cluster::VERSION)?.required()?;
            let current_bytes = observed
                .get(k::Cluster::VOLUME)?
                .required()?
                .get(k::Volume::SIZE_BYTES)?
                .required()?;
            if !before.inspect(|old| version.with_text(|v| v == plan.version || v == old))??
                || (size != plan.bytes_per_broker && size != current_bytes)
            {
                return Err(ContractError::Scope);
            }
        } else {
            equal(version, plan.version)?;
            if size != plan.bytes_per_broker {
                return Err(ContractError::Scope);
            }
        }
    }
    networks::endpoints(s, item, plan, pending)
}
