use super::*;
use review::Backup;
use source::Parent;

pub(super) fn expiry(s: Subject<'_>, now: Timestamp) -> Result<()> {
    if let Some(value) = s.get("expires_at") {
        valid(Timestamp::parse(value.text()?)? > now)?;
    }
    Ok(())
}

struct Evidence<'a> {
    instance_name: Observed<'a>,
    node_type: Observed<'a>,
    disk: Observed<'a>,
    name: Observed<'a>,
    size: u64,
    status: Observed<'a>,
    expires: Presence<Observed<'a>>,
    created: Presence<Observed<'a>>,
}

fn proof<'a>(
    s: Subject<'_>,
    t: Track,
    r: &MongoDbReview<'a>,
    parent: Parent<'_>,
) -> Result<Evidence<'a>> {
    let target = field(s, "snapshot_id")?.text()?;
    let Locality::Regional(region) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    macro_rules! read {
        ($m:ident,$v:expr,$size:ident $(,$disk:ident)?) => {{
            let backup = $v.data()?;
            observed(backup.get($m::Snapshot::ID)?.required()?, target)?;
            observed(
                backup.get($m::Snapshot::REGION)?.required()?,
                region.as_str(),
            )?;
            let source = backup.get($m::Snapshot::INSTANCE_ID)?.required()?;
            parent.id.inspect(|id| observed(source, id))??;
            Ok(Evidence {
                instance_name: backup.get($m::Snapshot::INSTANCE_NAME)?.required()?,
                node_type: backup.get($m::Snapshot::NODE_TYPE)?.required()?,
                disk: backup.get($m::Snapshot::VOLUME_TYPE)?.required()?
                    $(.get($m::$disk::TYPE_)?.required()?)?,
                name: backup.get($m::Snapshot::NAME)?.required()?,
                size: backup.get($m::Snapshot::$size)?.required()?,
                status: backup.get($m::Snapshot::STATUS)?.required()?,
                expires: backup.get($m::Snapshot::EXPIRES_AT)?,
                created: backup.get($m::Snapshot::CREATED_AT)?,
            })
        }};
    }
    match (t, r.backup.ok_or(ContractError::Intent)?) {
        (Track::Stable, Backup::Stable(v)) => read!(v1, v, SIZE_BYTES),
        (Track::Alpha, Backup::Alpha(v)) => read!(alpha, v, SIZE, SnapshotVolumeType),
        _ => Err(ContractError::Scope),
    }
}

impl Evidence<'_> {
    fn available(&self, now: Timestamp) -> Result<()> {
        consent(self.status.inspect(|status| status == "ready")?)?;
        if let Presence::Value(created) = self.created {
            consent(created.inspect(Timestamp::parse)?? <= now)?;
        }
        match self.expires {
            Presence::Value(end) => consent(now < end.inspect(Timestamp::parse)??),
            Presence::Null => Ok(()),
            Presence::Absent => Err(ContractError::Missing),
        }
    }
}

fn restore_type(s: Subject<'_>, t: Track) -> Result<&str> {
    match t {
        Track::Stable => field(s, "volume_type")?.text(),
        Track::Alpha => required(field(s, "volume")?, "volume_type")?.text(),
    }
}

pub(super) fn modify(
    s: Subject<'_>,
    t: Track,
    r: &MongoDbReview<'_>,
    parent: Parent<'_>,
) -> Result<()> {
    let backup = proof(s, t, r, parent)?;
    match r.effect {
        Some(Change::DeleteSnapshot) => {
            consent(backup.status.inspect(|v| matches!(v, "ready" | "error"))?)
        }
        Some(Change::UpdateSnapshot { now }) => {
            backup.available(now)?;
            if s.get("name").is_none() && s.get("expires_at").is_none() {
                return Err(ContractError::Missing);
            }
            expiry(s, now)
        }
        Some(Change::Restore { now, occupied }) => {
            backup.available(now)?;
            limit(occupied.len(), 4096)?;
            let target = field(s, "instance_name")?.text()?;
            for (name, _) in occupied {
                label(name)?;
                consent(!name.eq_ignore_ascii_case(target))?;
            }
            for source in [parent.name, backup.instance_name] {
                consent(!source.inspect(|v| v.eq_ignore_ascii_case(target))?)?;
            }
            instances::topology(s, t)?;
            catalog::offer(
                r,
                t,
                field(s, "node_type")?.text()?,
                restore_type(s, t)?,
                catalog::Capacity::Restore(backup.size),
            )
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn restored(s: Subject<'_>, t: Track, data: &Value, size: u64) -> Result<()> {
    let r = approval(s.intent)?;
    let parent = source::parent(s, t, r)?;
    let backup = proof(s, t, r, parent)?;
    let id = data.required("id")?;
    let snapshot = field(s, "snapshot_id")?.text()?;
    scoped(
        parent
            .id
            .inspect(|source| id.with_text(|new| new != source && new != snapshot))??,
    )?;
    scoped(size >= backup.size)?;
    let Some(Change::Restore { occupied, .. }) = r.effect else {
        return Err(ContractError::Intent);
    };
    scoped(id.with_text(|new| {
        !occupied
            .iter()
            .any(|(_, existing)| existing.is_some_and(|id| id.as_str() == new))
    })?)?;
    catalog::offer(
        r,
        t,
        field(s, "node_type")?.text()?,
        restore_type(s, t)?,
        catalog::Capacity::Provision(size),
    )?;
    echo(data.required("name")?, field(s, "instance_name")?)?;
    equal(
        data.required("volume")?.required("type")?,
        restore_type(s, t)?,
    )?;
    if let Some(source) = data.get("snapshot_id")? {
        equal(source, snapshot)?;
    }
    Ok(())
}

fn scope(s: Subject<'_>, t: Track, op: &str, data: &Value, size: u64) -> Result<()> {
    let source = data.required("instance_id")?;
    let r = approval(s.intent)?;
    if let Some(inventory) = r.inventory {
        return scoped(source.with_text(|id| inventory.iter().any(|entry| entry.as_str() == id))?);
    }
    let parent = source::parent(s, t, r)?;
    bind(source, parent.id)?;
    if op == "CreateSnapshot" {
        bind(data.required("instance_name")?, parent.name)?;
        bind(data.required("node_type")?, parent.node_type)?;
    }
    if matches!(op, "DeleteSnapshot" | "UpdateSnapshot") {
        let backup = proof(s, t, r, parent)?;
        scoped(backup.size == size)?;
        bind(data.required("instance_name")?, backup.instance_name)?;
        bind(data.required("node_type")?, backup.node_type)?;
        bind(volume_type(data, t)?, backup.disk)?;
        if let Presence::Value(created) = backup.created {
            scoped(when(data, "created_at")? == Some(created.inspect(Timestamp::parse)??))?;
        }
        if s.get("name").is_none() {
            bind(data.required("name")?, backup.name)?;
        }
        if s.get("expires_at").is_none() {
            let previous = match backup.expires {
                Presence::Value(at) => Some(at.inspect(Timestamp::parse)??),
                _ => None,
            };
            scoped(when(data, "expires_at")? == previous)?;
        }
    }
    Ok(())
}

fn volume_type(data: &Value, t: Track) -> Result<&Value> {
    let volume = data.required("volume_type")?;
    match t {
        Track::Stable => Ok(volume),
        Track::Alpha => Ok(volume.required("type")?),
    }
}

pub(super) fn check(s: Subject<'_>, t: Track, op: &str, data: &Value) -> Result<()> {
    identifier(s, data, "snapshots")?;
    if let Some(target) = s.path("snapshot_id") {
        echo(data.required("id")?, target)?;
    }
    name(s, data)?;
    data.required("instance_name")?.with_text(label)??;
    data.required("node_type")?.with_text(label)??;
    let size = validation::unsigned(data.required(t.size())?)?;
    scope(s, t, op, data, size)?;
    let status = data.required("status")?;
    status.with_text(label)??;
    if status.with_text(|v| v == "ready")? {
        valid(size > 0)?;
    }
    let volume = volume_type(data, t)?;
    volume.with_text(catalog::disk)??;
    if op == "CreateSnapshot" {
        bind(volume, source::parent(s, t, approval(s.intent)?)?.volume)?;
    }
    let end = when(data, "expires_at")?;
    if let Some(expected) = s.get("expires_at") {
        scoped(end == Some(Timestamp::parse(expected.text()?)?))?;
    }
    if let Some(start) = when(data, "created_at")? {
        valid(end.is_none_or(|v| v > start))?;
        valid(when(data, "updated_at")?.is_none_or(|v| v >= start))?;
    }
    Ok(())
}
