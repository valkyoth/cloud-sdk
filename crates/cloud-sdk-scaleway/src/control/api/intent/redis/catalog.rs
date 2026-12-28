use super::*;
use model::{
    ClusterVersion, ListClusterVersionsResponse, ListNodeTypes, ListNodeTypesResponse, NodeType,
};

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        "ListNodeTypes" => {
            let items = data.required("node_types")?.array()?;
            unique(items, Some("name"), 100)?;
            for item in items {
                equal(item.required("zone")?, zone(s)?.as_str())?;
                item.required("name")?.with_text(token)??;
                if item.required("disabled")?.boolean()?
                    && !matches!(s.query("include_disabled_types"), Some(Part::Bool(true)))
                {
                    return Err(ContractError::Scope);
                }
                if validation::unsigned(item.required("memory")?)? == 0
                    || validation::unsigned(item.required("vcpus")?)? == 0
                {
                    return Err(ContractError::Value);
                }
                item.required("stock_status")?.with_text(label)??;
            }
        }
        "ListClusterVersions" => {
            let versions = data.required("versions")?.array()?;
            unique(versions, Some("version"), 100)?;
            for version in versions {
                equal(version.required("zone")?, zone(s)?.as_str())?;
                if let (Some(a), Some(b)) = (
                    timestamp(version, "released_at")?,
                    timestamp(version, "end_of_life_at")?,
                ) && a >= b
                {
                    return Err(ContractError::Combination);
                }
                if let Some(settings) = version.get("available_settings")? {
                    let settings = settings.array()?;
                    unique(settings, Some("name"), 256)?;
                    for item in settings {
                        item.required("name")?.with_text(token)??;
                        item.required("type")?.with_text(label)??;
                        if let (Some(low), Some(high)) =
                            (optional(item, "min_value")?, optional(item, "max_value")?)
                            && validation::signed(low)? > validation::signed(high)?
                        {
                            return Err(ContractError::Combination);
                        }
                        if let Some(rule) = optional(item, "regex")?
                            && rule.with_text(str::len)? > 4096
                        {
                            return Err(ContractError::Limit);
                        }
                    }
                }
            }
        }
        _ => return Err(ContractError::Route),
    }
    Ok(())
}

pub(super) fn size(part: &Part<'_>) -> Result<u32> {
    let n = part.integer()?;
    if !(1..=6).contains(&n) {
        return Err(ContractError::Limit);
    }
    u32::try_from(n).map_err(|_| ContractError::Value)
}

pub(super) fn version<'a>(
    s: Subject<'_>,
    evidence: &RedisReview<'a>,
    name: &str,
) -> Result<View<'a, ClusterVersion>> {
    let list = evidence
        .versions
        .ok_or(ContractError::Intent)?
        .data()?
        .get(ListClusterVersionsResponse::VERSIONS)?
        .required()?;
    for entry in list.iter() {
        let version = entry?;
        if version
            .get(ClusterVersion::VERSION)?
            .required()?
            .inspect(|x| x == name)?
        {
            same(
                version.get(ClusterVersion::ZONE)?.required()?,
                zone(s)?.as_str(),
            )?;
            return Ok(version);
        }
    }
    Err(ContractError::Combination)
}

fn node<'a>(
    s: Subject<'_>,
    page: &'a ControlResponse<ListNodeTypes>,
    name: &str,
) -> Result<View<'a, NodeType>> {
    let list = page
        .data()?
        .get(ListNodeTypesResponse::NODE_TYPES)?
        .required()?;
    for entry in list.iter() {
        let node = entry?;
        if node
            .get(NodeType::NAME)?
            .required()?
            .inspect(|x| x == name)?
        {
            same(node.get(NodeType::ZONE)?.required()?, zone(s)?.as_str())?;
            return Ok(node);
        }
    }
    Err(ContractError::Combination)
}

fn available<'a>(
    s: Subject<'_>,
    evidence: &RedisReview<'a>,
    name: &str,
) -> Result<View<'a, NodeType>> {
    let target = node(s, evidence.nodes.ok_or(ContractError::Intent)?, name)?;
    if target.get(NodeType::DISABLED)?.required()?
        || !target
            .get(NodeType::STOCK_STATUS)?
            .required()?
            .inspect(|x| matches!(x, "available" | "low_stock"))?
    {
        return Err(ContractError::Intent);
    }
    if target.get(NodeType::BETA)?.required()? {
        evidence.require(Effect::BetaNode)?;
    }
    Ok(target)
}

pub(super) fn order(s: Subject<'_>, evidence: &RedisReview<'_>) -> Result<u32> {
    version(s, evidence, text(s, "version")?)?;
    available(s, evidence, text(s, "node_type")?)?;
    size(s.get("cluster_size").ok_or(ContractError::Missing)?)
}

pub(super) fn migrate(
    s: Subject<'_>,
    evidence: &RedisReview<'_>,
    current: &View<'_, Cluster>,
) -> Result<()> {
    match (s.get("version"), s.get("node_type"), s.get("cluster_size")) {
        (Some(value), None, None) => {
            let requested = value.text()?;
            version(s, evidence, requested)?;
            if current
                .get(Cluster::VERSION)?
                .required()?
                .inspect(|name| name == requested)?
            {
                return Err(ContractError::Combination);
            }
            let upgrades = current.get(Cluster::UPGRADABLE_VERSIONS)?.required()?;
            for choice in upgrades.iter() {
                if choice?.inspect(|name| name == requested)? {
                    return Ok(());
                }
            }
            Err(ContractError::Combination)
        }
        (None, Some(typ), None) => {
            let requested = typ.text()?;
            let target = available(s, evidence, requested)?;
            let page = evidence.nodes.ok_or(ContractError::Intent)?;
            let previous = current
                .get(Cluster::NODE_TYPE)?
                .required()?
                .inspect(|name| {
                    if name == requested {
                        return Err(ContractError::Combination);
                    }
                    // A second page can fill a gap, never replace an observation.
                    match (node(s, page, name), evidence.previous_nodes) {
                        (Err(ContractError::Combination), Some(other)) => node(s, other, name),
                        (Ok(_), Some(_)) => Err(ContractError::Combination),
                        (result, _) => result,
                    }
                })??;
            let cores = target.get(NodeType::VCPUS)?.required()?;
            let old_cores = previous.get(NodeType::VCPUS)?.required()?;
            let ram = target.get(NodeType::MEMORY)?.required()?;
            let old_ram = previous.get(NodeType::MEMORY)?.required()?;
            if cores < old_cores || ram < old_ram || (cores == old_cores && ram == old_ram) {
                return Err(ContractError::Combination);
            }
            Ok(())
        }
        (None, None, Some(value)) => {
            let n = size(value)?;
            let previous = current.get(Cluster::CLUSTER_SIZE)?.required()?;
            if previous < 3 || n <= previous {
                return Err(ContractError::Combination);
            }
            if current.get(Cluster::TLS_ENABLED)?.required()? {
                evidence.require(Effect::ScaleWithoutRenewal)?;
            }
            endpoints::capacity(current, n)
        }
        _ => Err(ContractError::Combination),
    }
}
