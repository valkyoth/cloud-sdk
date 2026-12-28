use super::*;

pub(super) fn request(s: Subject<'_>, op: &str, r: Review<'_>) -> Result<Credentials> {
    let w = match (op, r.action) {
        ("GetHubMetrics", Action::HubMetrics(window)) => window,
        ("GetDeviceMetrics", Action::DeviceMetrics(device, window)) => {
            bind(s, "device_id", device.as_str())?;
            window
        }
        _ => return Err(ContractError::Intent),
    };
    let elapsed = w.through.seconds().saturating_sub(w.start.seconds());
    let year = 365 * 86_400;
    if !(1..=16_384).contains(&w.samples)
        || elapsed > year
        || elapsed == year && w.through.nanos() > w.start.nanos()
    {
        return Err(ContractError::Limit);
    }
    if w.through <= w.start {
        return Err(ContractError::Value);
    }
    same(Timestamp::parse(required(s, "start_date")?)? == w.start)?;
    Ok(Credentials::None)
}

fn identity(s: Subject<'_>, r: Review<'_>, key: &str, v: &Value) -> Result<()> {
    match key {
        "hub_id" => equal(v, r.parent()?),
        "device_id" => equal(v, required(s, "device_id")?),
        "project_id" => equal(
            v,
            s.account().project().ok_or(ContractError::Scope)?.as_str(),
        ),
        "region" => equal(v, Region::FrPar.as_str()),
        _ => Ok(()),
    }
}

pub(super) fn response(s: Subject<'_>, data: &Value, r: Review<'_>) -> Result<()> {
    let (Action::HubMetrics(w) | Action::DeviceMetrics(_, w)) = r.action else {
        return Err(ContractError::Intent);
    };
    for key in ["hub_id", "device_id"] {
        if let Some(value) = data.get(key)? {
            identity(s, r, key, value)?;
        }
    }
    let mut budget = w.samples;
    let series = data.required("metrics")?.array()?;
    bound(series.len(), 128)?;
    for item in series {
        scope(s, item)?;
        item.required("name")?.with_text(|v| label(v, 255))??;
        if let Some(meta) = item.get("metadata")? {
            let mut entries = 32usize;
            output::visit(meta, |key, value| {
                entries = entries.checked_sub(1).ok_or(ContractError::Limit)?;
                label(key, 128)?;
                identity(s, r, key, value)?;
                value.with_text(|v| label(v, 1024))?
            })?;
        }
        let points = item.required("points")?.array()?;
        budget = budget
            .checked_sub(points.len())
            .ok_or(ContractError::Limit)?;
        let mut last = None;
        for point in points {
            let at = Measurement::read(point)?.timestamp();
            if !(w.start..=w.through).contains(&at) || last.is_some_and(|prev| prev >= at) {
                return Err(ContractError::Value);
            }
            last = Some(at);
        }
    }
    Ok(())
}
