use super::*;
use review::Offers;

pub(super) fn disk(kind: &str) -> Result<()> {
    valid(matches!(kind, "sbs_5k" | "sbs_15k"))
}

pub(super) fn engine(t: Track, value: &str) -> Result<[u32; 3]> {
    let mut parts = value.split('.');
    let mut version = [0; 3];
    let count = if t == Track::Stable { 2 } else { 3 };
    for slot in version.iter_mut().take(count) {
        let n = parts.next().ok_or(ContractError::Value)?;
        *slot = crate::wire::scalar::parse_u32(n)?;
    }
    valid(parts.next().is_none() && version[0] != 0)?;
    Ok(version)
}

pub(super) fn version(s: Subject<'_>, t: Track, data: &Value) -> Result<()> {
    let version = data.required("version")?;
    version.with_text(|v| engine(t, v))??;
    if let Some(expected) = s.query("version") {
        echo(version, expected)?;
    }
    if let (Some(release), Some(end)) = (when(data, "released_at")?, when(data, "end_of_life_at")?)
    {
        valid(release < end)?;
    }
    if let Some(settings) = data.get("available_settings")? {
        let items = settings.array()?;
        limit(items.len(), 128)?;
        unique(items, "name")?;
        for setting in items {
            setting.required("property_type")?.with_text(label)??;
            if let (Some(a), Some(b)) = (present(setting, "int_min")?, present(setting, "int_max")?)
            {
                valid(a.signed()? <= b.signed()?)?;
            }
            if let (Some(a), Some(b)) = (
                present(setting, "float_min")?,
                present(setting, "float_max")?,
            ) {
                let read = |v: &Value| {
                    v.with_number(str::parse::<f32>)?
                        .map_err(|_| ContractError::Value)
                };
                valid(read(a)? <= read(b)?)?;
            }
            if let Some(regex) = present(setting, "string_constraint")? {
                limit(regex.with_text(str::len)?, 4096)?;
            }
        }
    }
    Ok(())
}

pub(super) fn node(s: Subject<'_>, t: Track, data: &Value) -> Result<()> {
    data.required("stock_status")?.with_text(label)??;
    if data.required("disabled")?.boolean()? {
        let filter = t.key("include_disabled", "include_disabled_types");
        scoped(matches!(s.query(filter), Some(Part::Bool(true))))?;
    }
    valid(data.required("vcpus")?.unsigned()? > 0)?;
    valid(validation::unsigned(data.required(t.key("memory_bytes", "memory"))?)? > 0)?;
    let disks = data.required("available_volume_types")?.array()?;
    limit(disks.len(), 32)?;
    unique(disks, "type")?;
    for entry in disks {
        let n = |v1, alpha| validation::unsigned(entry.required(t.key(v1, alpha))?);
        let min = n("min_size_bytes", "min_size")?;
        let max = n("max_size_bytes", "max_size")?;
        let chunk = n("chunk_size_bytes", "chunk_size")?;
        valid(min > 0 && min <= max && chunk > 0 && chunk <= max)?;
    }
    Ok(())
}

pub(super) enum Capacity {
    Provision(u64),
    Grow(u64),
    Restore(u64),
}

impl Capacity {
    fn check(self, min: u64, max: u64, chunk: u64) -> Result<()> {
        // Restore has no disk-size input. Only reject a known impossible
        // fit here; the service determines the actual allocation.
        match self {
            Self::Restore(bytes) => valid(bytes > 0 && bytes <= max),
            Self::Provision(bytes) | Self::Grow(bytes) => valid(
                bytes <= max
                    && bytes
                        .checked_sub(min)
                        .is_some_and(|n| n.is_multiple_of(chunk)),
            ),
        }
    }
}

pub(super) fn offer(
    r: &MongoDbReview<'_>,
    t: Track,
    node: &str,
    kind: &str,
    size: Capacity,
) -> Result<()> {
    disk(kind)?;
    macro_rules! select {
        ($m:ident, $response:expr, $min:ident, $max:ident, $chunk:ident) => {{
            let types = $response
                .data()?
                .get($m::ListNodeTypesResponse::NODE_TYPES)?
                .required()?;
            for item in types.iter() {
                let row = item?;
                if !row
                    .get($m::NodeType::NAME)?
                    .required()?
                    .inspect(|s| s == node)?
                {
                    continue;
                }
                consent(!row.get($m::NodeType::DISABLED)?.required()?)?;
                if !matches!(size, Capacity::Grow(_)) {
                    consent(
                        row.get($m::NodeType::STOCK_STATUS)?
                            .required()?
                            .inspect(|s| matches!(s, "available" | "low_stock"))?,
                    )?;
                }
                let disks = row.get($m::NodeType::AVAILABLE_VOLUME_TYPES)?.required()?;
                for value in disks.iter() {
                    let disk = value?;
                    if disk
                        .get($m::NodeTypeVolumeType::TYPE_)?
                        .required()?
                        .inspect(|v| v == kind)?
                    {
                        return size.check(
                            disk.get($m::NodeTypeVolumeType::$min)?.required()?,
                            disk.get($m::NodeTypeVolumeType::$max)?.required()?,
                            disk.get($m::NodeTypeVolumeType::$chunk)?.required()?,
                        );
                    }
                }
            }
            Err(ContractError::Intent)
        }};
    }
    match (t, r.offers.ok_or(ContractError::Intent)?) {
        (Track::Stable, Offers::Stable(v)) => {
            select!(v1, v, MIN_SIZE_BYTES, MAX_SIZE_BYTES, CHUNK_SIZE_BYTES)
        }
        (Track::Alpha, Offers::Alpha(v)) => select!(alpha, v, MIN_SIZE, MAX_SIZE, CHUNK_SIZE),
        _ => Err(ContractError::Scope),
    }
}

pub(super) fn available(r: &MongoDbReview<'_>, t: Track, target: &str) -> Result<()> {
    use review::Versions;
    engine(t, target)?;
    macro_rules! selected {
        ($m:ident, $page:expr, $now:expr $(,$released:ident)?) => {{
            let list = $page.data()?.get($m::ListVersionsResponse::VERSIONS)?.required()?;
            for row in list.iter() {
                let item = row?;
                if !item.get($m::Version::VERSION)?.required()?.inspect(|v| v == target)? {
                    continue;
                }
                $(if let Presence::Value(release) = item.get($m::Version::$released)? {
                    consent(release.inspect(Timestamp::parse)?? <= $now)?;
                })?
                if let Presence::Value(end) = item.get($m::Version::END_OF_LIFE_AT)? {
                    consent($now < end.inspect(Timestamp::parse)??)?;
                }
                return Ok(());
            }
            Err(ContractError::Intent)
        }};
    }
    match (t, r.versions.ok_or(ContractError::Intent)?) {
        (Track::Stable, Versions::Stable(page, now)) => selected!(v1, page, now, RELEASED_AT),
        (Track::Alpha, Versions::Alpha(page, now)) => selected!(alpha, page, now),
        _ => Err(ContractError::Scope),
    }
}
