use super::*;

mod server;
pub(super) use server::address;

pub(super) fn check(s: Subject<'_>, spec: &Spec, action: &str, data: &Value) -> Result<()> {
    match action {
        "GetBMCAccess" | "StartBMCAccess" => return credentials::bmc(s, data),
        "GetDefaultPartitioningSchema" => return layout::observed(data),
        "GetServerMetrics" => return metrics(s, data),
        "BatchCreateServers" => return server::batch(s, spec, data),
        _ => {}
    }
    let items = if let Some(page) = spec.pages {
        let rows = data.required(page.name)?.array()?;
        unique(rows, 100)?;
        rows
    } else {
        core::slice::from_ref(data)
    };
    for item in items {
        match action {
            "GetOffer" | "ListOffers" => catalog(s, spec, item, "offers", "offer_id")?,
            "GetOS" | "ListOS" => catalog(s, spec, item, "os", "os_id")?,
            "GetOption" | "ListOptions" => catalog(s, spec, item, "options", "option_id")?,
            "ListSettings" | "UpdateSetting" => {
                member(s, item)?;
                resource(s, spec, item, "settings", "setting_id")?;
                let enabled = item.required("enabled")?.boolean()?;
                if let Some(Part::Bool(requested)) = s.get("enabled")
                    && *requested != enabled
                {
                    return Err(ContractError::Scope);
                }
            }
            "ListServerEvents" => {
                check_account(s.account(), item)?;
                item.required("action")?.with_text(|v| label(v, 256))??;
                if let Some(parent) = item.get("server_id")? {
                    equal(parent, required(s, "server_id")?)?;
                }
                if let Some(actual) = item.get("zone")? {
                    equal(actual, zone(s)?.as_str())?;
                }
                times(item)?;
            }
            "CreateServer"
            | "DeleteServer"
            | "StartServer"
            | "ListServers"
            | "GetServer"
            | "UpdateServer"
            | "InstallServer"
            | "AddOptionServer"
            | "DeleteOptionServer"
            | "StopServer"
            | "RebootServer"
            | "UpdateServerCommitment"
            | "UpgradeServerCommitment"
            | "MigrateServerToMonthlyOffer" => {
                server::check(s, spec, action, item)?;
            }
            _ => return Err(ContractError::Route),
        }
    }
    Ok(())
}

pub(super) fn unique(items: &[Value], maximum: usize) -> Result<()> {
    if items.len() > maximum {
        return Err(ContractError::Limit);
    }
    for (index, item) in items.iter().enumerate() {
        let id = item.required("id")?;
        id.with_text(uuid)??;
        for previous in items.iter().take(index) {
            let seen = previous.required("id")?;
            if id.with_text(|name| seen.with_text(|v| v == name))?? {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn resource(
    s: Subject<'_>,
    spec: &Spec,
    item: &Value,
    kind: &str,
    key: &str,
) -> Result<()> {
    if let Some(path) = s.path(key) {
        echo(item.required("id")?, path)?;
    }
    if let Some(value) = item.get("srn")? {
        value.with_text(|v| {
            let srn = Srn::parse(v).map_err(|_| ContractError::Value)?;
            srn.verify_scope(spec.service, s.destination.locality(), None, kind)
                .map_err(|_| ContractError::Scope)?;
            equal(item.required("id")?, srn.resource_id())
        })??;
    }
    Ok(())
}

pub(super) fn times(item: &Value) -> Result<()> {
    let instant = |key| -> Result<Option<Timestamp>> {
        let Some(v) = item.get(key)?.filter(|v| v.kind() != Json::Null) else {
            return Ok(None);
        };
        Ok(Some(v.with_text(Timestamp::parse)??))
    };
    if let (Some(a), Some(b)) = (instant("created_at")?, instant("updated_at")?)
        && b < a
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn catalog(s: Subject<'_>, spec: &Spec, item: &Value, kind: &str, key: &str) -> Result<()> {
    identity(s, item)?;
    resource(s, spec, item, kind, key)?;
    let name = item.required("name")?;
    name.with_text(|v| label(v, 255))??;
    if let Some(Part::Text(needle)) = s.query("name")
        && !name.with_text(|v| v.contains(needle))?
    {
        return Err(ContractError::Scope);
    }
    if kind == "offers" {
        if let Some(period) = s.query("subscription_period") {
            echo(item.required("subscription_period")?, period)?;
        }
        if let Some(disks) = item.get("disks")? {
            let disks = disks.array()?;
            if disks.len() > 32 {
                return Err(ContractError::Limit);
            }
            for disk in disks {
                if validation::unsigned(disk.required("capacity")?)? == 0 {
                    return Err(ContractError::Value);
                }
            }
        }
        if let Some(options) = item.get("options")? {
            unique(options.array()?, 100)?;
            for item in options.array()? {
                option(item)?;
            }
        }
        if let Some(commitments) = item.get("commitments_available")? {
            for commitment in commitments.array()? {
                discount(commitment)?;
            }
        }
    } else if kind == "options" {
        option(item)?;
    }
    Ok(())
}

fn discount(item: &Value) -> Result<()> {
    if let Some(percent) = item.get("discount_rate_percent")?
        && percent.unsigned()? > 100
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn option(item: &Value) -> Result<()> {
    for name in [
        "license",
        "private_network",
        "public_bandwidth",
        "remote_access",
        "certification",
    ] {
        if let Some(description) = item.get(name)?.filter(|v| v.kind() != Json::Null) {
            equal(item.required("type")?, name)?;
            if name == "license" {
                description.required("os_id")?.with_text(uuid)??;
            }
        }
    }
    Ok(())
}

fn metrics(s: Subject<'_>, data: &Value) -> Result<()> {
    let pings = data.required("pings")?;
    if let Some(meta) = pings.get("metadata")? {
        if let Some(id) = meta.get("server_id")? {
            equal(id, required(s, "server_id")?)?;
        }
        if let Some(actual) = meta.get("zone")? {
            equal(actual, zone(s)?.as_str())?;
        }
        check_account(s.account(), meta)?;
    }
    let points = pings.required("points")?.array()?;
    if points.len() > 4096 {
        return Err(ContractError::Limit);
    }
    let mut last = None;
    let mut ascending = None;
    for point in points {
        let reading = Measurement::read(point)?;
        let time = reading.timestamp();
        if let Some(previous) = last {
            if previous == time || ascending.is_some_and(|up| up != (time > previous)) {
                return Err(ContractError::Value);
            }
            ascending = Some(time > previous);
        }
        last = Some(time);
    }
    Ok(())
}
