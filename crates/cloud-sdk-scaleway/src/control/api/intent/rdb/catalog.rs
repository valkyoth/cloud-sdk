//! Versioned catalog data remains observational. Never execute a setting,
//! evaluate provider regexes, or treat a new permission as an existing grant.
use super::*;

pub(super) fn node(s: Subject<'_>, v: &Value) -> Result<()> {
    resources::scope(s, v)?;
    checked(v.required("name")?, label)?;
    checked(v.required("stock_status")?, label)?;
    if v.required("vcpus")?.unsigned()? == 0 || validation::unsigned(v.required("memory")?)? == 0 {
        return Err(ContractError::Value);
    }
    if matches!(s.query("include_disabled_types"), Some(Part::Bool(false)))
        && v.required("disabled")?.boolean()?
    {
        return Err(ContractError::Scope);
    }
    // The catalog can return null for this deprecated constraint.
    if let Some(constraint) = present(v, "volume_constraint")? {
        sizes(constraint)?;
    }
    if let Some(volumes) = v.get("available_volume_types")? {
        let items = volumes.array()?;
        limit(items.len(), 64)?;
        for (i, vol) in items.iter().enumerate() {
            checked(vol.required("type")?, label)?;
            unique(prior(items, i)?, vol, &["type"])?;
            sizes(vol)?;
        }
    }
    Ok(())
}

fn sizes(v: &Value) -> Result<()> {
    let min = validation::unsigned(v.required("min_size")?)?;
    let max = validation::unsigned(v.required("max_size")?)?;
    if min > max {
        return Err(ContractError::Value);
    }
    if let Some(chunk) = v.get("chunk_size")? {
        validation::unsigned(chunk)?;
    }
    Ok(())
}

pub(super) fn engine(s: Subject<'_>, item: &Value) -> Result<()> {
    resources::scope(s, item)?;
    checked(item.required("name")?, label)?;
    if let Some(url) = item.get("logo_url")? {
        checked(url, diagnostics::url)?;
    }
    let versions = item.required("versions")?.array()?;
    limit(versions.len(), 256)?;
    let filter = s.query("version");
    let mut matched = filter.is_none();
    for (i, v) in versions.iter().enumerate() {
        let version = v.required("version")?;
        checked(version, label)?;
        unique(prior(versions, i)?, v, &["version"])?;
        matched |= filter.is_some_and(|expected| echo(version, expected).is_ok());
        diagnostics::chronology(v, "release_date", "end_of_life")?;
        for key in ["available_settings", "available_init_settings"] {
            if let Some(options) = v.get(key)? {
                let options = options.array()?;
                limit(options.len(), 1024)?;
                for setting in options {
                    checked(setting.required("name")?, label)?;
                    checked(setting.required("property_type")?, label)?;
                    if let (Some(a), Some(b)) =
                        (present(setting, "int_min")?, present(setting, "int_max")?)
                        && a.signed()? > b.signed()?
                    {
                        return Err(ContractError::Value);
                    }
                    if let (Some(a), Some(b)) = (
                        present(setting, "float_min")?,
                        present(setting, "float_max")?,
                    ) && finite(a)? > finite(b)?
                    {
                        return Err(ContractError::Value);
                    }
                }
            }
        }
    }
    if !matched {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn finite(value: &Value) -> Result<f64> {
    value
        .with_number(|v| v.parse::<f64>().ok().filter(|n| n.is_finite()))?
        .ok_or(ContractError::Value)
}

pub(super) fn settings(v: &Value) -> Result<()> {
    let settings = v.array()?;
    limit(settings.len(), 256)?;
    for (i, item) in settings.iter().enumerate() {
        checked(item.required("name")?, label)?;
        unique(prior(settings, i)?, item, &["name"])?;
        limit(item.required("value")?.with_text(str::len)?, 4096)?;
    }
    Ok(())
}

pub(super) fn database(s: Subject<'_>, item: &Value) -> Result<()> {
    checked(item.required("name")?, label)?;
    checked(item.required("owner")?, label)?;
    let managed = item.required("managed")?.boolean()?;
    if let Some(owner) = s.query("owner") {
        echo(item.required("owner")?, owner)?;
    }
    let size = validation::unsigned(item.required("size")?)?;
    if matches!(s.query("skip_size_retrieval"), Some(Part::Bool(true))) && size != 0
        || matches!(s.query("managed"), Some(Part::Bool(expected)) if *expected != managed)
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn user(item: &Value) -> Result<()> {
    checked(item.required("name")?, label)?;
    item.required("is_admin")?.boolean()?;
    Ok(())
}

pub(super) fn privilege(s: Subject<'_>, item: &Value) -> Result<()> {
    for key in ["database_name", "user_name"] {
        let value = item.required(key)?;
        checked(value, label)?;
        if let Some(filter) = s.query(key) {
            echo(value, filter)?;
        }
    }
    checked(item.required("permission")?, label)
}

pub(super) fn network(value: &str) -> Result<(core::net::IpAddr, u32)> {
    let (address, bits) = value.split_once('/').ok_or(ContractError::Value)?;
    let address = address
        .parse::<core::net::IpAddr>()
        .map_err(|_| ContractError::Value)?;
    let prefix = crate::wire::scalar::parse_u32(bits)?;
    if prefix > if address.is_ipv4() { 32 } else { 128 } {
        return Err(ContractError::Value);
    }
    Ok((address, prefix))
}

pub(super) fn acl(item: &Value) -> Result<()> {
    item.required("ip")?.with_text(network)??;
    for key in ["action", "protocol", "direction"] {
        checked(item.required(key)?, label)?;
    }
    if let Some(port) = item.get("port")? {
        // Deprecated; some observations represent all ports with zero.
        u16::try_from(port.unsigned()?).map_err(|_| ContractError::Value)?;
    }
    Ok(())
}
