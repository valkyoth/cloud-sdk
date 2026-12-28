use super::*;
use instance::v1::api::{MigrationPlan, SnapshotOutput, VolumeOutput};

pub(super) fn change(
    s: Subject<'_>,
    b: BodyFields<'_>,
    action: &str,
    review: &ComputeIntent<'_>,
) -> Result<()> {
    match action {
        "CreateVolume" => {
            if b.value("size").is_some() == b.value("base_snapshot").is_some() {
                return Err(ContractError::Combination);
            }
        }
        "UpdateVolume" | "SetVolume" => {
            b.resize(review)?;
            if let Some(server) = b.nested("server")? {
                review.relationship(path(s, "id")?, Some(server.require("id")?))?;
            }
        }
        "CreateSnapshot" => {
            let from_volume = b.value("volume_id").is_some();
            let from_object = b.has("bucket") || b.has("key") || b.has("size");
            if from_volume == from_object {
                return Err(ContractError::Combination);
            }
            if from_object {
                b.storage(s, "key", review)?;
                if b.number("size")?.is_none() {
                    return Err(ContractError::Missing);
                }
            }
        }
        "ExportSnapshot" => b.storage(s, "key", review)?,
        "SetSnapshot" => {
            if b.require("id")? != path(s, "snapshot_id")? {
                return Err(ContractError::Scope);
            }
            if let Some(base) = b.nested("base_volume")? {
                id(base.require("id")?)?;
            }
            if b.number("size")? != review.disk_size.map(i128::from) {
                return Err(ContractError::Intent);
            }
        }
        "CreateImage" | "SetImage" | "UpdateImage" => {
            if action == "SetImage" {
                let root = b.nested("root_volume")?.ok_or(ContractError::Missing)?;
                id(root.require("id")?)?;
            }
            if let Some(Part::Map(items)) = b.get("extra_volumes") {
                if action == "UpdateImage" {
                    review.require(Effect::Replace)?;
                }
                for (slot, value) in items {
                    if crate::wire::scalar::parse_u32(slot)? == 0 {
                        return Err(ContractError::Value);
                    }
                    let extra = BodyFields::object(value)?;
                    if extra.value("id").is_none() && extra.value("size").is_none() {
                        return Err(ContractError::Missing);
                    }
                }
            }
        }
        _ => return Err(ContractError::Route),
    }
    Ok(())
}

pub(super) fn migration(
    s: Subject<'_>,
    b: BodyFields<'_>,
    action: &str,
    review: &ComputeIntent<'_>,
) -> Result<()> {
    review.require(Effect::LegacyMigration)?;
    if action == "PlanBlockMigration" {
        return Ok(());
    }
    let plan = review.migration.ok_or(ContractError::Intent)?.data()?;
    let supplied = b.require("validation_key")?;
    if !plan
        .get(MigrationPlan::VALIDATION_KEY)?
        .required()?
        .inspect(|key| key == supplied)?
    {
        return Err(ContractError::Intent);
    }
    let Locality::Zonal(zone) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    let project = project(s)?;
    let owner = s.account().organization().map(|org| org.as_str());
    let mut matched = false;
    if let Presence::Value(disk) = plan.get(MigrationPlan::VOLUME)? {
        if !disk
            .get(VolumeOutput::PROJECT)?
            .required()?
            .inspect(|v| v == project)?
            || !disk
                .get(VolumeOutput::ZONE)?
                .required()?
                .inspect(|v| v == zone.as_str())?
            || owner.is_some()
                && !disk
                    .get(VolumeOutput::ORGANIZATION)?
                    .required()?
                    .inspect(|v| Some(v) == owner)?
        {
            return Err(ContractError::Scope);
        }
        if let Some(expected) = b.text("volume_id")? {
            matched = disk
                .get(VolumeOutput::ID)?
                .required()?
                .inspect(|v| v == expected)?;
        }
    }
    for snapshot in plan.get(MigrationPlan::SNAPSHOTS)?.required()?.iter() {
        let snapshot = snapshot?;
        if !snapshot
            .get(SnapshotOutput::PROJECT)?
            .required()?
            .inspect(|v| v == project)?
            || !snapshot
                .get(SnapshotOutput::ZONE)?
                .required()?
                .inspect(|v| v == zone.as_str())?
            || owner.is_some()
                && !snapshot
                    .get(SnapshotOutput::ORGANIZATION)?
                    .required()?
                    .inspect(|v| Some(v) == owner)?
        {
            return Err(ContractError::Scope);
        }
        if let Some(expected) = b.text("snapshot_id")? {
            matched |= snapshot
                .get(SnapshotOutput::ID)?
                .required()?
                .inspect(|v| v == expected)?;
        }
    }
    if !matched {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn plan(s: Subject<'_>, data: &Value) -> Result<()> {
    let b = BodyFields(s.fields);
    let mut matched = false;
    if let Some(disk) = optional(data, "volume")? {
        v1::resource(s, disk, "volume")?;
        if let Some(selected) = b.get("volume_id") {
            echo(disk.required("id")?, selected)?;
            matched = true;
        }
    }
    let snapshots = data.required("snapshots")?.array()?;
    if snapshots.len() > 512 {
        return Err(ContractError::Limit);
    }
    for (n, item) in snapshots.iter().enumerate() {
        v1::resource(s, item, "snapshot")?;
        let actual = item.required("id")?;
        if let Some(selected) = b.get("snapshot_id") {
            matched |= echo(actual, selected).is_ok();
        }
        for earlier in snapshots.iter().take(n) {
            if actual
                .with_text(|id| equal(earlier.required("id")?, id))?
                .is_ok()
            {
                return Err(ContractError::Duplicate);
            }
        }
    }
    if !matched {
        return Err(ContractError::Scope);
    }
    data.required("validation_key")?.with_text(name)?
}
