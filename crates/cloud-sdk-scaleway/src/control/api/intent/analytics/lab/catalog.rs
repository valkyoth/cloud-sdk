use super::*;

pub(super) fn versions(s: Subject<'_>, data: &Value, key: &str, kind: &str) -> Result<()> {
    response::page(data, key, "name", |item| {
        response::named(s, item)?;
        for version in response::collection(item, "versions", "version", 128)? {
            let value = version.required("version")?;
            value.with_text(token)??;
            response::resource(s, version, kind, value)?;
            response::chronology(version, &["created_at", "updated_at"])?;
            response::chronology(version, &["created_at", "end_of_life"])?;
        }
        Ok(())
    })
}

pub(super) fn node(s: Subject<'_>, data: &Value) -> Result<()> {
    let name = data.required("name")?;
    name.with_text(token)??;
    response::resource(s, data, "node-types", name)?;
    response::chronology(data, &["created_at", "updated_at"])?;
    if let Some(description) = response::present(data, "description")? {
        description.with_text(|v| document(v, 4096))??;
    }
    data.required("stock_status")?
        .with_text(|v| text(v, 64))??;
    valid((1..=4096).contains(&response::number(data, "vcpus")?))?;
    valid((1..=65_536).contains(&validation::unsigned(data.required("memory_gigabytes")?)?))?;
    let gpu = response::number(data, "gpus")?;
    valid(gpu <= 256)?;
    if let Some(vram) = response::present(data, "vram_gigabytes")? {
        let gb = validation::unsigned(vram)?;
        valid(gb <= 65_536 && (gpu != 0 || gb == 0))?;
    }
    match optional(s, "resource_type")? {
        Some("cpu") => scope(gpu == 0)?,
        Some("gpu") => scope(gpu > 0)?,
        _ => {}
    }
    let targets = data.required("targets")?.array()?;
    bound(targets.len(), 16)?;
    let mut matched = s.query("targets").is_none();
    for (i, target) in targets.iter().enumerate() {
        target.with_text(|v| text(v, 64))??;
        if let Some(Part::Array(filters)) = s.query("targets") {
            matched |= target.with_text(|v| filters.iter().any(|f| f.text() == Ok(v)))?;
        }
        for previous in targets.iter().take(i) {
            if response::same(target, previous)? {
                return Err(ContractError::Duplicate);
            }
        }
    }
    scope(matched)
}
