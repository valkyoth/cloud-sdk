use super::*;

pub(in super::super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    if spec.service.as_str() == "file" {
        return file::response(s, spec, data);
    }
    let kind = match action(spec)? {
        "ListVolumeTypes" => {
            for row in data.required("volume_types")?.array()? {
                // Alpha catalog rows do not declare a zone. Still reject a
                // conflicting echo, including on an otherwise valid page.
                if spec.key != block::v1alpha1::api::ListVolumeTypes::ID
                    || row.get("zone")?.is_some()
                {
                    local(s, row)?;
                }
                nonempty(row.required("type")?)?;
            }
            return Ok(());
        }
        "ListVolumes" | "GetVolume" | "CreateVolume" | "UpdateVolume" => "volumes",
        "ListSnapshots"
        | "GetSnapshot"
        | "CreateSnapshot"
        | "UpdateSnapshot"
        | "ExportSnapshotToObjectStorage"
        | "ImportSnapshotFromObjectStorage"
        | "ImportSnapshotFromS3" => "snapshots",
        _ => return Err(ContractError::Route),
    };
    if action(spec)?.starts_with("List") {
        let rows = data.required(kind)?.array()?;
        unique(rows)?;
        for row in rows {
            resource(s, spec, row, kind)?;
        }
        return Ok(());
    }
    resource(s, spec, data, kind)
}

pub(super) fn local(s: Subject<'_>, row: &Value) -> Result<()> {
    match s.destination.locality() {
        Locality::Zonal(z) => equal(row.required("zone")?, z.as_str()),
        Locality::Regional(r) => equal(row.required("region")?, r.as_str()),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn nonempty(v: &Value) -> Result<()> {
    guard(
        v.with_text(|t| !t.trim().is_empty() && !t.contains(char::is_control))?,
        ContractError::Value,
    )
}

pub(super) fn unique(rows: &[Value]) -> Result<()> {
    // IDs are public UUIDs, never names, payload fields or credentials.
    let mut ids = alloc::vec::Vec::new();
    ids.try_reserve_exact(rows.len())
        .map_err(|_| ContractError::Allocation)?;
    for item in rows {
        ids.push(item.required("id")?.with_text(|s| {
            id(s)?;
            <[u8; 36]>::try_from(s.as_bytes()).map_err(|_| ContractError::Value)
        })??);
    }
    ids.sort_unstable();
    guard(
        !ids.windows(2).any(|p| p.first() == p.last()),
        ContractError::Duplicate,
    )
}

pub(super) fn identity(s: Subject<'_>, spec: &Spec, row: &Value, kind: &str) -> Result<()> {
    local(s, row)?;
    let resource = row.required("id")?;
    resource.with_text(id)??;
    if let Some(srn) = row.get("srn")? {
        srn.with_text(|text| {
            let srn = Srn::parse(text).map_err(|_| ContractError::Value)?;
            srn.verify_scope(spec.service, s.destination.locality(), None, kind)
                .map_err(|_| ContractError::Scope)?;
            equal(resource, srn.resource_id())
        })??;
    }
    Ok(())
}

pub(super) fn resource(s: Subject<'_>, spec: &Spec, row: &Value, kind: &str) -> Result<()> {
    check_account(s.account(), row)?;
    identity(s, spec, row, kind)?;
    let project = row.required("project_id")?;
    if let Some(account) = s.account().project() {
        equal(project, account.as_str())?;
    } else {
        let org = s.account().organization().ok_or(ContractError::Scope)?;
        equal(row.required("organization_id")?, org.as_str())?;
        project.with_text(id)??;
    }
    let (field, ids) = match kind {
        "volumes" => ("volume_id", "volume_ids"),
        "snapshots" => ("snapshot_id", "snapshot_ids"),
        "file-systems" => ("filesystem_id", "filesystem_ids"),
        _ => return Err(ContractError::Route),
    };
    let resource = row.required("id")?;
    if let Some(want) = s.path(field) {
        echo(resource, want)?;
    }
    if let Some(Part::Array(choices)) = s.query(ids) {
        guard(
            resource.with_text(|v| choices.iter().any(|choice| choice.text() == Ok(v)))?,
            ContractError::Scope,
        )?;
    }
    let status = row.required("status")?;
    nonempty(status)?;
    if matches!(s.query("include_deleted"), Some(Part::Bool(false))) {
        guard(!status.with_text(|v| v == "deleted")?, ContractError::Value)?;
    }
    let size = row.required("size")?;
    if size.kind() == Kind::Null {
        guard(
            spec.service.as_str() == "file" && kind == "snapshots",
            ContractError::Value,
        )?;
    } else {
        let n = validation::unsigned(size)?;
        guard(n > 0 && n.is_multiple_of(GB), ContractError::Value)?;
    }
    if let Some(Part::Bool(public)) = s.get("public") {
        guard(
            row.required("public")?.boolean()? == *public,
            ContractError::Scope,
        )?;
    } else if spec.key == "block/v1/Api/CreateSnapshot" {
        guard(!row.required("public")?.boolean()?, ContractError::Scope)?;
    }
    if let Some(key) = s.get("kms_key_id") {
        echo(row.required("kms_key_id")?, key)?;
    }
    for (field, parent) in [
        ("volume_id", "parent_volume"),
        ("filesystem_id", "parent_filesystem"),
    ] {
        if kind == "snapshots"
            && let Some(source) = s.get(field)
        {
            echo(row.required(parent)?.required("id")?, source)?;
        }
    }
    if let Some(Part::Object(fields)) = s.get("from_snapshot")
        && kind == "volumes"
    {
        let want =
            input::find(fields, Location::Body, "snapshot_id").ok_or(ContractError::Missing)?;
        echo(row.required("parent_snapshot_id")?, want)?;
    }
    if matches!(kind, "volumes" | "snapshots") {
        let wanted = s.query("product_resource_id").map(Part::text).transpose()?;
        let mut matched = wanted.is_none();
        if let Some(list) = row.get("references")?.filter(|v| v.kind() != Kind::Null) {
            let refs = list.array()?;
            unique(refs)?;
            for item in refs {
                let resource_id = item.required("product_resource_id")?;
                resource_id.with_text(id)??;
                nonempty(item.required("product_resource_type")?)?;
                matched |= resource_id.with_text(|v| Some(v) == wanted)?;
            }
        }
        guard(matched, ContractError::Scope)?;
    }
    Ok(())
}
