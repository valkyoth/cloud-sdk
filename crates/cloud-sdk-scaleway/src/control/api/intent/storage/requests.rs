use super::*;

const MAX: u64 = 10_000_000_000_000;

pub(in super::super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    if spec.service.as_str() == "file" {
        return file::request(s, spec, intent);
    }
    let op = action(spec)?;
    let Locality::Zonal(zone) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    if op == "ListVolumeTypes" {
        return Ok(());
    }
    let project = s.account().project().ok_or(ContractError::Scope)?;
    if op.starts_with("List")
        || matches!(
            op,
            "CreateVolume"
                | "CreateSnapshot"
                | "ImportSnapshotFromS3"
                | "ImportSnapshotFromObjectStorage"
        )
    {
        target(s, "project_id")?;
    }
    common(s, spec)?;
    if spec.method == Method::Get {
        return Ok(());
    }

    let review = approved(s, spec, intent, project)?;
    let visibility = match s.get("public") {
        Some(Part::Bool(value)) => Some(*value),
        None => None,
        _ => return Err(ContractError::Value),
    };
    guard(review.public == visibility, ContractError::Intent)?;
    if let Some(iops) = s.get("perf_iops") {
        guard(
            matches!(iops.integer()?, 5_000 | 15_000),
            ContractError::Value,
        )?;
    }
    use StorageChange as C;
    match (op, review.change) {
        ("CreateVolume", change) => create(s, change, GB, MAX),
        ("CreateSnapshot", C::Snapshot(parent)) => check(s, "volume_id", parent),
        ("UpdateSnapshot", C::Update(id)) => check(s, "snapshot_id", id),
        ("UpdateVolume", change) => resize(s, change, "volume_id", GB, MAX, false),
        ("DeleteSnapshot", C::Delete(id, 0)) => check(s, "snapshot_id", id),
        ("DeleteVolume", C::Delete(id, 0)) => check(s, "volume_id", id),
        ("ExportSnapshotToObjectStorage", C::Export(snapshot, region, bucket, key)) => {
            check(s, "snapshot_id", snapshot)?;
            object(s, zone.region(), region, bucket, key)
        }
        (
            "ImportSnapshotFromObjectStorage" | "ImportSnapshotFromS3",
            C::Import(region, bucket, key),
        ) => {
            object(s, zone.region(), region, bucket, key)?;
            if let Some(n) = number(s, "size")? {
                capacity(n, 1_000_000_000_000)?;
            }
            Ok(())
        }
        _ => Err(ContractError::Intent),
    }
}

fn object(
    s: Subject<'_>,
    expected: Region,
    region: Region,
    bucket: BucketName<'_>,
    key: &str,
) -> Result<()> {
    guard(
        expected == region && bucket.as_str() == target(s, "bucket")? && key == target(s, "key")?,
        ContractError::Scope,
    )?;
    guard(
        !key.is_empty() && key.len() <= 1024 && !key.contains(char::is_control),
        ContractError::Value,
    )
}

pub(super) fn approved<'a>(
    s: Subject<'_>,
    spec: &Spec,
    intent: Intent<'a>,
    project: ProjectId<'_>,
) -> Result<&'a StorageReview<'a>> {
    let Approval::Storage(review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    guard(
        review.operation == spec.key
            && review.project == project
            && review.locality == s.destination.locality(),
        ContractError::Intent,
    )?;
    Ok(review)
}

pub(super) fn common(s: Subject<'_>, spec: &Spec) -> Result<()> {
    for f in s.fields {
        match (f.field.name, &f.part) {
            (_, Part::Null) => return Err(ContractError::Value),
            ("name", Part::Text(n)) if n.trim().is_empty() || n.contains(char::is_control) => {
                return Err(ContractError::Value);
            }
            (
                "volume_id"
                | "snapshot_id"
                | "filesystem_id"
                | "kms_key_id"
                | "resource_id"
                | "product_resource_id",
                Part::Text(n),
            ) => id(n)?,
            ("volume_ids" | "filesystem_ids" | "snapshot_ids", Part::Array(ids)) => {
                guard(!ids.is_empty(), ContractError::Value)?;
                let mut unique = alloc::vec::Vec::new();
                unique
                    .try_reserve_exact(ids.len())
                    .map_err(|_| ContractError::Allocation)?;
                for item in ids {
                    let value = item.text()?;
                    id(value)?;
                    unique.push(value);
                }
                unique.sort_unstable();
                guard(
                    !unique.windows(2).any(|p| p.first() == p.last()),
                    ContractError::Duplicate,
                )?;
            }
            _ => {}
        }
    }
    if spec.method == Method::Patch && s.fields.iter().all(|f| f.field.location != Location::Body) {
        return Err(ContractError::Missing);
    }
    Ok(())
}

pub(super) fn check(s: Subject<'_>, field: &str, reviewed: ResourceId<'_>) -> Result<()> {
    guard(
        target(s, field)? == reviewed.as_str(),
        ContractError::Intent,
    )
}

fn number(s: Subject<'_>, field: &str) -> Result<Option<u64>> {
    s.get(field)
        .map(|p| u64::try_from(p.integer()?).map_err(|_| ContractError::Value))
        .transpose()
}

fn source<'a>(s: Subject<'a>, field: &str) -> Result<Subject<'a>> {
    let Some(Part::Object(fields)) = s.get(field) else {
        return Err(ContractError::Missing);
    };
    Ok(Subject { fields, ..s })
}

pub(super) fn create(s: Subject<'_>, change: StorageChange<'_>, min: u64, max: u64) -> Result<()> {
    let (observed, expected) = match change {
        StorageChange::Empty(size) => {
            let raw = number(s, "size")?;
            let n = match (raw, s.get("from_empty"), s.get("from_snapshot")) {
                (Some(n), None, None) => Some(n),
                (None, Some(_), None) => number(source(s, "from_empty")?, "size")?,
                _ => return Err(ContractError::Combination),
            };
            (n.ok_or(ContractError::Missing)?, size)
        }
        StorageChange::Restore {
            snapshot,
            original,
            resize,
        } => {
            if s.get("size").is_some() || s.get("from_empty").is_some() {
                return Err(ContractError::Combination);
            }
            let from = source(s, "from_snapshot")?;
            check(from, "snapshot_id", snapshot)?;
            capacity(original, max)?;
            guard(
                original >= min && resize.is_none_or(|n| n >= original),
                ContractError::Limit,
            )?;
            let requested = number(from, "size")?;
            guard(requested == resize, ContractError::Intent)?;
            (requested.unwrap_or(original), resize.unwrap_or(original))
        }
        _ => return Err(ContractError::Intent),
    };
    capacity(observed, max)?;
    guard(observed >= min, ContractError::Limit)?;
    guard(observed == expected, ContractError::Intent)
}

pub(super) fn resize(
    s: Subject<'_>,
    change: StorageChange<'_>,
    field: &str,
    min: u64,
    max: u64,
    strict: bool,
) -> Result<()> {
    match (change, number(s, "size")?) {
        (StorageChange::Resize(resource, old, new), Some(n)) => {
            check(s, field, resource)?;
            capacity(old, max)?;
            capacity(n, max)?;
            guard(
                old >= min && (n > old || (!strict && n == old)),
                ContractError::Limit,
            )?;
            guard(new == n, ContractError::Intent)
        }
        (StorageChange::Update(resource), None) => check(s, field, resource),
        _ => Err(ContractError::Intent),
    }
}
