use super::*;

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        "ListNodeTypes" => page(data, "node_types", "name", |v| offer(s, v)),
        "ListVersions" => page(data, "versions", "version", |v| release(s, v)),
        _ => Err(ContractError::Route),
    }
}

fn offer(s: Subject<'_>, v: &Value) -> Result<()> {
    kafka_identity(s, v, "node-types", "name", None)?;
    v.required("name")?.with_text(capacity::name)??;
    v.required("stock_status")?.with_text(|x| label(x, 64))??;
    if v.required("disabled")?.boolean()?
        && !matches!(s.get("include_disabled_types"), Some(Part::Bool(true)))
    {
        return Err(ContractError::Scope);
    }
    if v.required("vcpus")?.unsigned()? == 0
        || validation::unsigned(v.required("memory_bytes")?)? == 0
    {
        return Err(ContractError::Value);
    }
    let disks = v.required("available_volume_types")?.array()?;
    if disks.len() > 32 {
        return Err(ContractError::Limit);
    }
    for (i, disk) in disks.iter().enumerate() {
        disk.required("type")?.with_text(|v| label(v, 64))??;
        unique(disks, i, disk, "type")?;
        capacity::bounds(
            validation::unsigned(disk.required("min_size_bytes")?)?,
            validation::unsigned(disk.required("max_size_bytes")?)?,
            validation::unsigned(disk.required("chunk_size_bytes")?)?,
        )?;
    }
    Ok(())
}

fn release(s: Subject<'_>, v: &Value) -> Result<()> {
    kafka_identity(s, v, "versions", "version", None)?;
    let value = v.required("version")?;
    value.with_text(capacity::version)??;
    if let Some(filter) = s.query("version") {
        echo(value, filter)?;
    }
    if let Some(settings) = v.get("available_settings")? {
        check_settings(settings, true)?;
    }
    Ok(())
}

// Generated groups reject competing values; require a concrete choice too.
pub(super) fn check_settings(settings: &Value, definitions: bool) -> Result<()> {
    let list = settings.array()?;
    if list.len() > 512 {
        return Err(ContractError::Limit);
    }
    for (i, item) in list.iter().enumerate() {
        item.required("name")?.with_text(|v| label(v, 255))??;
        unique(list, i, item, "name")?;
        if definitions {
            property(item)?;
        } else if let Some(value) = optional(item, "string_value")? {
            value.with_text(|v| bounded(v, 16384))??;
        } else if optional(item, "int_value")?.is_none()
            && optional(item, "bool_value")?.is_none()
            && optional(item, "float_value")?.is_none()
        {
            return Err(ContractError::Missing);
        }
    }
    Ok(())
}

fn bounded(value: &str, limit: usize) -> Result<()> {
    if value.len() > limit {
        return Err(ContractError::Limit);
    }
    if value.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn property(s: &Value) -> Result<()> {
    if let Some(item) = optional(s, "bool_property")? {
        item.required("default_value")?.boolean()?;
    } else if let Some(item) = optional(s, "string_property")? {
        item.required("default_value")?
            .with_text(|v| bounded(v, 16384))??;
        if let Some(rule) = optional(item, "string_constraint")? {
            // This is a provider string, not an instruction to compile a pattern.
            rule.with_text(|v| bounded(v, 4096))??;
        }
    } else if let Some(item) = optional(s, "int_property")? {
        let min = item.required("min")?.signed()?;
        let max = item.required("max")?.signed()?;
        if !(min..=max).contains(&item.required("default_value")?.signed()?) {
            return Err(ContractError::Value);
        }
    } else if let Some(item) = optional(s, "float_property")? {
        let n = |key| {
            item.required(key)?
                .with_number(|v| v.parse::<f32>())?
                .map_err(|_| ContractError::Value)
        };
        if !(n("min")?..=n("max")?).contains(&n("default_value")?) {
            return Err(ContractError::Value);
        }
    } else {
        return Err(ContractError::Missing);
    }
    Ok(())
}
