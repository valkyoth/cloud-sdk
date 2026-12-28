use super::*;
use catalog::Capacity;
use source::Parent;

const FREQUENCY: &str = "snapshot_schedule_frequency_hours";
const RETENTION: &str = "snapshot_schedule_retention_days";
const ENABLED: &str = "is_snapshot_schedule_enabled";

pub(super) fn topology(s: Subject<'_>, t: Track) -> Result<()> {
    valid(matches!(field(s, t.nodes())?.integer()?, 1 | 3))
}

fn requested_disk(s: Subject<'_>, t: Track) -> Result<(&str, u64)> {
    let v = field(s, "volume")?;
    let kind = required(v, t.key("type", "volume_type"))?.text()?;
    let n = required(v, t.key("size_bytes", "volume_size"))?.integer()?;
    Ok((kind, u64::try_from(n).map_err(|_| ContractError::Value)?))
}

pub(super) fn create(s: Subject<'_>, t: Track, r: &MongoDbReview<'_>, public: bool) -> Result<()> {
    topology(s, t)?;
    access::username(field(s, "user_name")?.text()?)?;
    catalog::available(r, t, field(s, "version")?.text()?)?;
    let (kind, size) = requested_disk(s, t)?;
    catalog::offer(
        r,
        t,
        field(s, "node_type")?.text()?,
        kind,
        Capacity::Provision(size),
    )?;
    networks::provision(s, t, public)
}

fn policy(s: Subject<'_>) -> bool {
    [FREQUENCY, RETENTION, ENABLED]
        .iter()
        .any(|key| s.get(key).is_some())
}

pub(super) fn update(s: Subject<'_>, schedule: bool) -> Result<()> {
    if !s.fields.iter().any(|f| f.field.location == Location::Body) {
        return Err(ContractError::Missing);
    }
    consent(schedule == policy(s))?;
    for key in [FREQUENCY, RETENTION] {
        if let Some(value) = s.get(key) {
            valid((1..=i128::from(i32::MAX)).contains(&value.integer()?))?;
        }
    }
    Ok(())
}

fn resize(s: Subject<'_>, t: Track) -> Result<Option<u64>> {
    s.get(t.key("volume_size_bytes", "volume_size"))
        .map(|part| u64::try_from(part.integer()?).map_err(|_| ContractError::Value))
        .transpose()
}

pub(super) fn upgrade(
    s: Subject<'_>,
    t: Track,
    r: &MongoDbReview<'_>,
    parent: Parent<'_>,
) -> Result<()> {
    match (resize(s, t)?, s.get("version")) {
        (Some(size), None) => {
            valid(size > parent.size)?;
            parent.node_type.inspect(|node| {
                parent
                    .volume
                    .inspect(|kind| catalog::offer(r, t, node, kind, Capacity::Grow(size)))
            })??
        }
        (None, Some(target)) if t == Track::Stable => {
            let target = target.text()?;
            valid(
                catalog::engine(t, target)?
                    > parent.version.inspect(|v| catalog::engine(t, v))??,
            )?;
            source::advertised(r, target)?;
            catalog::available(r, t, target)
        }
        _ => Err(ContractError::Combination),
    }
}

fn schedule(s: Subject<'_>, data: &Value) -> Result<()> {
    let Some(settings) = data.get("snapshot_schedule")? else {
        return scoped(!policy(s));
    };
    let enabled = settings.required("enabled")?.boolean()?;
    if let Some(Part::Bool(requested)) = s.get(ENABLED) {
        scoped(*requested == enabled)?;
    }
    for (field, key) in [
        (FREQUENCY, "frequency_hours"),
        (RETENTION, "retention_days"),
    ] {
        let value = settings.required(key)?.signed()?;
        valid(value >= i64::from(enabled))?;
        if let Some(requested) = s.get(field) {
            scoped(requested.integer()? == i128::from(value))?;
        }
    }
    if let (Some(last), Some(next)) = (when(settings, "last_run")?, when(settings, "next_update")?)
    {
        valid(last < next)?;
    }
    Ok(())
}

fn tags(s: Subject<'_>, data: &Value) -> Result<()> {
    let Some(tags) = data.get("tags")? else {
        return scoped(s.get("tags").is_none());
    };
    let values = tags.array()?;
    limit(values.len(), 64)?;
    for (i, item) in values.iter().enumerate() {
        item.with_text(label)??;
        for previous in values.iter().take(i) {
            if same_text(item, previous)? {
                return Err(ContractError::Duplicate);
            }
        }
    }
    if let Some(Part::Array(wanted)) = s.get("tags") {
        scoped(s.query("tags").is_some() || wanted.len() == values.len())?;
        for entry in wanted {
            let tag = entry.text()?;
            scoped(
                values
                    .iter()
                    .any(|v| v.with_text(|name| name == tag) == Ok(true)),
            )?;
        }
    }
    Ok(())
}

fn previous(s: Subject<'_>, t: Track, data: &Value, size: u64) -> Result<()> {
    let parent = source::parent(s, t, approval(s.intent)?)?;
    if s.get("name").is_none() {
        bind(data.required("name")?, parent.name)?;
    }
    bind(data.required("node_type")?, parent.node_type)?;
    scoped(data.required(t.nodes())?.unsigned()? == u64::from(parent.nodes))?;
    bind(data.required("volume")?.required("type")?, parent.volume)?;
    // A configuring object may still report its original topology, never
    // an unrelated third size or engine. Re-read until ready before use.
    let pending = data
        .required("status")?
        .with_text(|v| matches!(v, "configuring" | "initializing"))?;
    let wanted = resize(s, t)?.unwrap_or(parent.size);
    scoped(size == wanted || pending && size == parent.size)?;
    let version = data.required("version")?;
    if let Some(target) = s.get("version") {
        let updated = target.text()?;
        if !pending || version.with_text(|v| v == updated)? {
            return equal(version, updated);
        }
    }
    bind(version, parent.version)
}

fn details(s: Subject<'_>, t: Track, data: &Value) -> Result<()> {
    if let Some(items) = data.get("settings")? {
        let settings = items.array()?;
        limit(settings.len(), 128)?;
        unique(settings, "name")?;
        for entry in settings {
            limit(entry.required("value")?.with_text(str::len)?, 4096)?;
        }
    }
    if let Some(items) = data.get("upgradable_versions")? {
        let versions = items.array()?;
        limit(versions.len(), 64)?;
        for version in versions {
            version.with_text(|v| catalog::engine(t, v))??;
        }
    }
    if let Some(items) = data.get("maintenances")? {
        let jobs = items.array()?;
        limit(jobs.len(), 64)?;
        unique(jobs, "id")?;
        for job in jobs {
            maintenance::child(s, job, data.required("id")?)?;
        }
    }
    tags(s, data)?;
    schedule(s, data)
}

pub(super) fn check(s: Subject<'_>, t: Track, op: &str, data: &Value) -> Result<()> {
    identifier(s, data, "instances")?;
    let project = s.account().project().ok_or(ContractError::Scope)?;
    equal(data.required("project_id")?, project.as_str())?;
    if let Some(id) = s.path("instance_id") {
        echo(data.required("id")?, id)?;
    }
    name(s, data)?;
    data.required("status")?.with_text(label)??;
    data.required("version")?
        .with_text(|v| catalog::engine(t, v))??;
    data.required("node_type")?.with_text(label)??;
    valid(matches!(data.required(t.nodes())?.unsigned()?, 1 | 3))?;
    let volume = data.required("volume")?;
    volume.required("type")?.with_text(catalog::disk)??;
    let size = validation::unsigned(volume.required(t.size())?)?;
    valid(size > 0)?;
    details(s, t, data)?;
    networks::check(s, t, op, data)?;
    match op {
        "CreateInstance" | "RestoreSnapshot" => {
            for key in ["node_type", t.nodes()] {
                echo(data.required(key)?, field(s, key)?)?;
            }
            if op == "RestoreSnapshot" {
                return backups::restored(s, t, data, size);
            }
            echo(data.required("version")?, field(s, "version")?)?;
            let (kind, bytes) = requested_disk(s, t)?;
            equal(volume.required("type")?, kind)?;
            scoped(size == bytes)
        }
        "UpdateInstance" | "DeleteInstance" | "UpgradeInstance" => previous(s, t, data, size),
        "ListInstances" | "GetInstance" => Ok(()),
        _ => Err(ContractError::Route),
    }
}
