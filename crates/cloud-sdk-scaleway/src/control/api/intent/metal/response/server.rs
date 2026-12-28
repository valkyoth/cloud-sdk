use super::*;

pub(super) fn batch(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let common = object(
        s,
        s.get("common_configuration")
            .ok_or(ContractError::Missing)?,
    )?;
    let configs = array(s, "servers", 100)?;
    let rows = data.required("servers")?.array()?;
    unique(rows, configs.len())?;
    for (index, row) in rows.iter().enumerate() {
        check(common, spec, "BatchCreateServers", row)?;
        let Some(host) = installed_host(row)? else {
            continue;
        };
        let mut matched = false;
        for input in configs {
            let config = object(s, input)?;
            let requested = required(config, "hostname")?;
            matched |= host.with_text(|name| name == requested)?;
        }
        if !matched {
            return Err(ContractError::Scope);
        }
        for earlier in rows.iter().take(index) {
            if let Some(other) = installed_host(earlier)?
                && host.with_text(|name| other.with_text(|s| s == name))??
            {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

fn installed_host(row: &Value) -> Result<Option<&Value>> {
    match row.get("install")? {
        Some(install) => Ok(install.get("hostname")?),
        None => Ok(None),
    }
}

pub(super) fn check(s: Subject<'_>, spec: &Spec, action: &str, item: &Value) -> Result<()> {
    identity(s, item)?;
    resource(s, spec, item, "servers", "server_id")?;
    item.required("organization_id")?.with_text(uuid)??;
    item.required("project_id")?.with_text(uuid)??;
    item.required("offer_id")?.with_text(uuid)??;
    if let Some(offer) = s.get("offer_id") {
        echo(item.required("offer_id")?, offer)?;
    }
    times(item)?;
    let status = item.required("status")?;
    status.with_text(|v| label(v, 64))??;
    if let Some(Part::Array(values)) = s.query("status")
        && !values.iter().any(|part| echo(status, part).is_ok())
    {
        return Err(ContractError::Scope);
    }
    if action != "BatchCreateServers"
        && let Some(Part::Text(expected)) = s.get("name")
    {
        let name = item.required("name")?;
        if action == "ListServers" {
            if !name.with_text(|v| v.contains(expected))? {
                return Err(ContractError::Scope);
            }
        } else {
            equal(name, expected)?;
        }
    }
    if let Some(Part::Array(values)) = s.query("tags") {
        let tags = item.required("tags")?.array()?;
        if tags.len() > 100 {
            return Err(ContractError::Limit);
        }
        for part in values {
            if !tags.iter().any(|tag| echo(tag, part).is_ok()) {
                return Err(ContractError::Scope);
            }
        }
    }
    if let Some(options) = item.get("options")? {
        unique(options.array()?, 100)?;
        for row in options.array()? {
            option(row)?;
        }
    }
    if let Some(filter) = s.query("option_id")
        && !item.required("options")?.array()?.iter().any(|opt| {
            opt.get("id")
                .is_ok_and(|id| id.is_some_and(|id| echo(id, filter).is_ok()))
        })
    {
        return Err(ContractError::Scope);
    }
    if let Some(ips) = item.get("ips")? {
        unique(ips.array()?, 100)?;
        for ip in ips.array()? {
            address(ip)?;
        }
    }
    for field in ["protected", "scheduled_deletion"] {
        if let Some(Part::Bool(value)) = s.get(field)
            && item.required(field)?.boolean()? != *value
        {
            return Err(ContractError::Scope);
        }
    }
    if action == "DeleteServer"
        && item
            .get("protected")?
            .is_some_and(|v| v.boolean() == Ok(true))
    {
        return Err(ContractError::Combination);
    }
    if let Some(commitment) = item.get("commitment")? {
        discount(commitment)?;
        if let Some(period) = s.get("period").or_else(|| s.get("commitment_period")) {
            echo(commitment.required("period")?, period)?;
        }
        if let Some(Part::Bool(expected)) = s.get("auto_renewal")
            && commitment.required("auto_renewal")?.boolean()? != *expected
        {
            return Err(ContractError::Scope);
        }
    }
    if let Some(install) = item.get("install")? {
        let expected = match s.get("install") {
            Some(input) => object(s, input)?,
            None => s,
        };
        installation(expected, action, install)?;
    }
    if let Some(rescue) = item.get("rescue_server")? {
        rescue.required("user")?.with_text(|v| label(v, 256))??;
        rescue
            .required("password")?
            .with_text(|v| label(v, 4096))??;
    }
    Ok(())
}

pub(in super::super) fn address(ip: &Value) -> Result<()> {
    let address = ip
        .required("address")?
        .with_text(str::parse::<core::net::IpAddr>)?
        .map_err(|_| ContractError::Value)?;
    equal(
        ip.required("version")?,
        if address.is_ipv4() { "IPv4" } else { "IPv6" },
    )
}

fn installation(s: Subject<'_>, action: &str, install: &Value) -> Result<()> {
    if let Some(id) = install.get("os_id")? {
        id.with_text(uuid)??;
    }
    if let Some(host) = install.get("hostname")? {
        host.with_text(hostname)??;
    }
    if let Some(expected) = s.get("os_id") {
        echo(install.required("os_id")?, expected)?;
    }
    if action != "BatchCreateServers"
        && let Some(expected) = s.get("hostname")
    {
        echo(install.required("hostname")?, expected)?;
    }
    if let Some(layout) = install.get("partitioning_schema")? {
        layout::observed(layout)?;
    }
    if let Some(keys) = install.get("ssh_key_ids")? {
        let keys = keys.array()?;
        if keys.len() > 100 {
            return Err(ContractError::Limit);
        }
        for (index, key) in keys.iter().enumerate() {
            key.with_text(uuid)??;
            for other in keys.iter().take(index) {
                if key.with_text(|s| other.with_text(|v| s == v))?? {
                    return Err(ContractError::Duplicate);
                }
            }
        }
        if matches!(
            action,
            "CreateServer" | "BatchCreateServers" | "InstallServer"
        ) && let Some(Part::Array(expected)) = s.get("ssh_key_ids")
            && (keys.len() != expected.len()
                || !expected
                    .iter()
                    .all(|e| keys.iter().any(|v| echo(v, e).is_ok())))
        {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}
