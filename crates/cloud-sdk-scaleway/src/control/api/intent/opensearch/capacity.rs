use super::*;
use db::{Deployment as D, NodeType as Node, NodeTypeVolumeType as Disk, Version, Volume};

pub(super) fn version(text: &str) -> Result<()> {
    label(text, 32)?;
    let (major, minor) = text.split_once('.').ok_or(ContractError::Value)?;
    if [major, minor].iter().any(|part| {
        !part.bytes().all(|b| b.is_ascii_digit())
            || part.len() > 1 && part.starts_with('0')
            || part.parse::<u32>().is_err()
    }) {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn check(spec: &OpenSearchCapacity<'_>) -> Result<()> {
    let node = spec.node;
    let release = spec.release;
    expect(node.get(Node::REGION)?, Region::FrPar.as_str())?;
    expect(release.get(Version::REGION)?, Region::FrPar.as_str())?;
    name(spec.node_type)?;
    version(spec.version)?;
    expect(node.get(Node::NAME)?, spec.node_type)?;
    expect(release.get(Version::VERSION)?, spec.version)?;
    confirm(
        !node.get(Node::DISABLED)?.required()? && !release.get(Version::DISABLED)?.required()?,
    )?;
    let beta = node.get(Node::BETA)?.required()? || release.get(Version::BETA)?.required()?;
    confirm(!beta || spec.allow_beta)?;
    confirm(
        node.get(Node::STOCK_STATUS)?
            .required()?
            .inspect(|s| matches!(s, "available" | "low_stock"))?,
    )?;
    if let Presence::Value(end) = release.get(Version::END_OF_LIFE)? {
        confirm(end.inspect(Timestamp::parse)?? > spec.now)?;
    }

    if spec.nodes == 0
        || spec.nodes > spec.max_nodes
        || spec.bytes_per_node == 0
        || spec
            .bytes_per_node
            .checked_mul(u64::from(spec.nodes))
            .is_none_or(|n| n > spec.max_bytes)
    {
        return Err(ContractError::Limit);
    }
    confirm(matches!(spec.storage, "sbs_5k" | "sbs_15k"))?;
    let kinds = node.get(Node::AVAILABLE_VOLUME_TYPES)?.required()?;
    for kind in kinds.iter() {
        let kind = kind?;
        if kind
            .get(Disk::TYPE_)?
            .required()?
            .inspect(|s| s == spec.storage)?
        {
            let min = kind.get(Disk::MIN_SIZE_BYTES)?.required()?;
            let max = kind.get(Disk::MAX_SIZE_BYTES)?.required()?;
            let step = kind.get(Disk::CHUNK_SIZE_BYTES)?.required()?;
            if !(min..=max).contains(&spec.bytes_per_node)
                || spec.bytes_per_node.checked_rem(step) != Some(0)
            {
                return Err(ContractError::Limit);
            }
            return Ok(());
        }
    }
    Err(ContractError::Scope)
}

fn requested_count(s: Subject<'_>) -> Result<Option<u64>> {
    match (s.get("node_count"), s.get("node_amount")) {
        (None, None) => Ok(None),
        (Some(Part::Unsigned(v)), None) | (None, Some(Part::Unsigned(v))) => Ok(Some(*v)),
        _ => Err(ContractError::Combination),
    }
}

pub(super) fn create(s: Subject<'_>, spec: &OpenSearchCapacity<'_>) -> Result<()> {
    check(spec)?;
    confirm(
        required(s, "node_type")? == spec.node_type && required(s, "version")? == spec.version,
    )?;
    confirm(requested_count(s)?.ok_or(ContractError::Missing)? == u64::from(spec.nodes))?;
    let volume = object(s, s.get("volume").ok_or(ContractError::Missing)?)?;
    let Some(Part::Unsigned(bytes)) = volume.get("size_bytes") else {
        return Err(ContractError::Missing);
    };
    confirm(required(volume, "type")? == spec.storage && *bytes == spec.bytes_per_node)
}

pub(super) fn upgrade(
    s: Subject<'_>,
    spec: &OpenSearchCapacity<'_>,
    current: &View<'_, D>,
) -> Result<()> {
    check(spec)?;
    expect(current.get(D::NODE_TYPE)?, spec.node_type)?;
    expect(current.get(D::VERSION)?, spec.version)?;
    let volume = current.get(D::VOLUME)?.required()?;
    expect(volume.get(Volume::TYPE_)?, spec.storage)?;
    let bytes = volume.get(Volume::SIZE_BYTES)?.required()?;
    let count = observed_count(current)?;
    match (requested_count(s)?, s.get("volume_size_bytes")) {
        (Some(target), None) => confirm(
            spec.bytes_per_node == bytes && target == u64::from(spec.nodes) && spec.nodes > count,
        ),
        (None, Some(Part::Unsigned(target))) => {
            confirm(spec.nodes == count && *target == spec.bytes_per_node && *target > bytes)
        }
        _ => Err(ContractError::Combination),
    }
}

pub(super) fn observed_count(current: &View<'_, D>) -> Result<u32> {
    match current.get(D::NODE_COUNT)? {
        Presence::Value(value) => Ok(value),
        _ => current.get(D::NODE_AMOUNT)?.required(),
    }
}

pub(super) fn catalog(s: Subject<'_>, item: &Value, is_node: bool) -> Result<()> {
    item.required("beta")?.boolean()?;
    item.required("disabled")?.boolean()?;
    if !is_node {
        provenance(s, item, "versions", "version", None)?;
        let version = item.required("version")?;
        version.with_text(|v| label(v, 64))??;
        if let Some(expected) = s.query("version") {
            echo(version, expected)?;
        }
        return Ok(());
    }
    provenance(s, item, "node-types", "name", None)?;
    item.required("name")?.with_text(name)??;
    item.required("stock_status")?
        .with_text(|v| label(v, 64))??;
    if item.required("vcpus")?.unsigned()? == 0
        || validation::unsigned(item.required("memory_bytes")?)? == 0
    {
        return Err(ContractError::Value);
    }
    if let Some(kinds) = item.get("available_volume_types")? {
        let kinds = kinds.array()?;
        distinct(kinds, "type", 16)?;
        for disk in kinds {
            disk.required("type")?.with_text(|v| label(v, 64))??;
            let min = validation::unsigned(disk.required("min_size_bytes")?)?;
            let max = validation::unsigned(disk.required("max_size_bytes")?)?;
            let step = validation::unsigned(disk.required("chunk_size_bytes")?)?;
            if min == 0 || min > max || step == 0 || step > max {
                return Err(ContractError::Value);
            }
        }
    }
    Ok(())
}
