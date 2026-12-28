use super::*;
use crate::identity::Zone;

const MIN: u64 = 25_000_000_000;
const MAX: u64 = 50_000_000_000_000;

fn zone(value: &str, region: Region) -> Result<()> {
    let z = Zone::parse(value).map_err(|_| ContractError::Value)?;
    guard(z.region() == region, ContractError::Scope)
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let Locality::Regional(region) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    let op = action(spec)?;
    requests::common(s, spec)?;
    match op {
        "ListFileSystemTypes" => return Ok(()),
        "ListAttachments" => {
            if s.get("filesystem_id").is_none() && s.get("resource_id").is_none() {
                return Err(ContractError::Missing);
            }
            if let Some(kind) = s.get("resource_type") {
                guard(kind.text()? == "instance_server", ContractError::Value)?;
            }
            if let Some(filter) = s.get("zone") {
                zone(filter.text()?, region)?;
            }
            return Ok(());
        }
        "ListSnapshots" | "ListFileSystems" => {
            target(
                s,
                if s.account().project().is_some() {
                    "project_id"
                } else {
                    "organization_id"
                },
            )?;
            return Ok(());
        }
        _ => {}
    }
    let project = s.account().project().ok_or(ContractError::Scope)?;
    if spec.method == Method::Get {
        return Ok(());
    }

    let review = requests::approved(s, spec, intent, project)?;
    guard(review.public.is_none(), ContractError::Intent)?;
    use StorageChange as C;
    match (op, review.change) {
        ("CreateFileSystem", change) => {
            if let Some(kind) = s.get("type") {
                let v = kind.text()?;
                guard(
                    !v.trim().is_empty() && !v.contains(char::is_control),
                    ContractError::Value,
                )?;
            }
            requests::create(s, change, MIN, MAX)
        }
        ("UpdateFileSystem", change) => {
            requests::resize(s, change, "filesystem_id", MIN, MAX, true)
        }
        ("DeleteFileSystem", C::Delete(id, 0)) => requests::check(s, "filesystem_id", id),
        ("CreateSnapshot", C::Snapshot(parent)) => requests::check(s, "filesystem_id", parent),
        ("UpdateSnapshot", C::Update(id)) | ("DeleteSnapshot", C::Delete(id, 0)) => {
            requests::check(s, "snapshot_id", id)
        }
        _ => Err(ContractError::Intent),
    }
}

fn attachment(s: Subject<'_>, spec: &Spec, row: &Value) -> Result<()> {
    responses::identity(s, spec, row, "attachments")?;
    for field in ["filesystem_id", "resource_id"] {
        let v = row.required(field)?;
        v.with_text(id)??;
        if let Some(filter) = s.query(field) {
            echo(v, filter)?;
        }
    }
    equal(row.required("resource_type")?, "instance_server")?;
    let location = row.get("zone")?.filter(|v| v.kind() != Kind::Null);
    if let Some(filter) = s.query("zone") {
        echo(location.ok_or(ContractError::Missing)?, filter)?;
    }
    if let Some(location) = location {
        let Locality::Regional(region) = s.destination.locality() else {
            return Err(ContractError::Route);
        };
        location.with_text(|z| zone(z, region))??;
    }
    Ok(())
}

fn price(v: &Value) -> Result<()> {
    let code = v.required("currency_code")?;
    guard(
        code.with_text(|s| s.len() == 3 && s.bytes().all(|c| c.is_ascii_uppercase()))?,
        ContractError::Value,
    )?;
    guard(
        validation::signed(v.required("units")?)? >= 0,
        ContractError::Value,
    )?;
    guard(
        (0..1_000_000_000).contains(&validation::signed(v.required("nanos")?)?),
        ContractError::Value,
    )
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let op = action(spec)?;
    let (field, kind) = match op {
        "ListFileSystemTypes" => {
            for row in data.required("filesystem_types")?.array()? {
                responses::nonempty(row.required("name")?)?;
                for field in ["filesystem_price_gb_per_hour", "snapshot_price_gb_per_hour"] {
                    if let Some(v) = row.get(field)?.filter(|v| v.kind() != Kind::Null) {
                        price(v)?;
                    }
                }
            }
            return Ok(());
        }
        "ListAttachments" => {
            let rows = data.required("attachments")?.array()?;
            responses::unique(rows)?;
            for row in rows {
                attachment(s, spec, row)?;
            }
            return Ok(());
        }
        "ListFileSystems" | "GetFileSystem" | "CreateFileSystem" | "UpdateFileSystem" => {
            ("filesystems", "file-systems")
        }
        "ListSnapshots" | "GetSnapshot" | "CreateSnapshot" | "UpdateSnapshot"
        | "DeleteSnapshot" => ("snapshots", "snapshots"),
        _ => return Err(ContractError::Route),
    };
    if op.starts_with("List") {
        let rows = data.required(field)?.array()?;
        responses::unique(rows)?;
        for row in rows {
            responses::resource(s, spec, row, kind)?;
        }
        Ok(())
    } else {
        responses::resource(s, spec, data, kind)
    }
}
