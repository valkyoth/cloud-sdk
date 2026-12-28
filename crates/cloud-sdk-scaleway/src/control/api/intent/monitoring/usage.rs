use super::*;

fn interval(raw: &str) -> Result<Duration> {
    let d = Duration::parse(raw)?;
    valid((1..=31_622_400).contains(&d.seconds()) && d.nanos() == 0)?;
    Ok(d)
}

pub(super) fn request(s: Subject<'_>, op: &str, a: Action<'_>) -> Result<()> {
    consent(matches!(a, Action::Inspect))?;
    if op == "GetUsageOverview" {
        if let Some(t) = text(s, "interval")? {
            interval(t)?;
        }
    } else if op != "ListProducts" {
        return Err(ContractError::Route);
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, op: &str, v: &Value) -> Result<()> {
    if op == "ListProducts" {
        return each(v, "products_list", "name", 100, |p| {
            scope(s, p)?;
            for k in ["name", "display_name", "family_name"] {
                check_text(p, k, 255)?;
            }
            strings(p, "resource_types", 128, 255)?;
            let metrics = p.required("available_metrics")?.array()?;
            bound(metrics.len(), 4096)?;
            for metric in metrics {
                metric.with_text(|m| label(m, 512))??;
            }
            Ok(())
        });
    }
    if op != "GetUsageOverview" {
        return Err(ContractError::Route);
    }
    let mut count = 0usize;
    let mut common = text(s, "interval")?.map(interval).transpose()?;
    for (field, origin, kind) in [
        ("scaleway_metrics_usage", "scaleway", "metrics"),
        ("scaleway_logs_usage", "scaleway", "logs"),
        ("external_metrics_usage", "external", "metrics"),
        ("external_logs_usage", "external", "logs"),
        ("external_traces_usage", "external", "traces"),
    ] {
        let Some(row) = v.get(field)? else { continue };
        count = count.saturating_add(1);
        regional(s, row)?;
        row.required("project_id")?;
        if let Some(id) = optional(row, "data_source_id")? {
            id.with_text(uuid)??;
            let tenant = project(s)?;
            same(!id.with_text(|v| v == tenant)?)?;
        }
        equal(row.required("data_source_type")?, kind)?;
        same(
            row.required("data_source_origin")?
                .with_text(|x| x == origin || origin == "external" && x == "custom")?,
        )?;
        equal(
            row.required("unit")?,
            if kind == "metrics" {
                "samples"
            } else {
                "bytes"
            },
        )?;
        get_num(row, "quantity_over_interval")?;
        if let Some(t) = optional(row, "interval")? {
            let d = t.with_text(interval)??;
            same(common.is_none_or(|old| old == d))?;
            common = Some(d);
        } else if s.get("interval").is_some() {
            return Err(ContractError::Missing);
        }
    }
    valid(count > 0)
}
