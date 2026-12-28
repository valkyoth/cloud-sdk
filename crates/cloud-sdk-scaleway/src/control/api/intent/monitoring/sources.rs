use super::*;
use r::{
    DataSource as D, GetConfigResponse as C, GetConfigResponseBounds as B,
    GetConfigResponseRetention as R,
};

const SAMPLES: &str = "ingestion_rate_limit_samples_per_second";
const BYTES: &str = "ingestion_rate_limit_bytes_per_second";
const SERIES: &str = "max_series";

pub(super) fn verified(s: Subject<'_>, v: &View<'_, D>, key: Option<&str>) -> Result<()> {
    observed(v.get(D::PROJECT_ID)?, project(s)?)?;
    observed(v.get(D::REGION)?, region(s)?.as_str())?;
    if let Some(key) = key {
        observed(v.get(D::ID)?, required(s, key)?)?;
    }
    Ok(())
}

pub(super) fn kind(t: &str) -> Result<CockpitKind> {
    match t {
        "metrics" => Ok(CockpitKind::Metrics),
        "logs" => Ok(CockpitKind::Logs),
        "traces" => Ok(CockpitKind::Traces),
        _ => Err(ContractError::Value),
    }
}

fn range(v: &Value, min: &str, max: &str, default: &str) -> Result<()> {
    let low = get_num(v, min)?;
    let high = get_num(v, max)?;
    valid(low <= high && (low..=high).contains(&get_num(v, default)?))
}

fn config(v: &Value) -> Result<()> {
    for f in [
        C::CUSTOM_METRICS_RETENTION,
        C::CUSTOM_LOGS_RETENTION,
        C::CUSTOM_TRACES_RETENTION,
        C::PRODUCT_METRICS_RETENTION,
        C::PRODUCT_LOGS_RETENTION,
    ] {
        let item = v.required(f.name())?;
        range(item, "min_days", "max_days", "default_days")?;
        valid(get_num(item, "min_days")? > 0)?;
    }
    for f in [
        C::CUSTOM_METRICS_INGESTION_RATE_LIMIT_SAMPLES_PER_SECOND,
        C::CUSTOM_METRICS_MAX_SERIES,
        C::CUSTOM_LOGS_INGESTION_RATE_LIMIT_BYTES_PER_SECOND,
        C::CUSTOM_TRACES_INGESTION_RATE_LIMIT_BYTES_PER_SECOND,
    ] {
        range(
            v.required(f.name())?,
            "min_value",
            "max_value",
            "default_value",
        )?;
    }
    valid(
        get_num(
            v.required(C::CUSTOM_METRICS_MAX_SERIES.name())?,
            "max_value",
        )? <= u64::from(u32::MAX),
    )
}

fn limit(v: View<'_, B>, approved: u64, requested: Option<u64>, old: Option<u64>) -> Result<()> {
    let min = v.get(B::MIN_VALUE)?.required()?;
    let max = v.get(B::MAX_VALUE)?.required()?;
    valid((min..=max).contains(&approved))?;
    same(
        requested
            .or(old)
            .unwrap_or(v.get(B::DEFAULT_VALUE)?.required()?)
            == approved,
    )
}

fn settings(s: Subject<'_>, p: &SourcePlan<'_>) -> Result<()> {
    same(p.config_region == region(s)?)?;
    let (field, retention, signal) = match p.limits {
        Limits::Metrics(..) => (
            "metrics_limits",
            C::CUSTOM_METRICS_RETENTION,
            CockpitKind::Metrics,
        ),
        Limits::Logs(_) => ("logs_limits", C::CUSTOM_LOGS_RETENTION, CockpitKind::Logs),
        Limits::Traces(_) => (
            "traces_limits",
            C::CUSTOM_TRACES_RETENTION,
            CockpitKind::Traces,
        ),
        Limits::Product(CockpitKind::Metrics) => {
            ("", C::PRODUCT_METRICS_RETENTION, CockpitKind::Metrics)
        }
        Limits::Product(CockpitKind::Logs) => ("", C::PRODUCT_LOGS_RETENTION, CockpitKind::Logs),
        _ => return Err(ContractError::Combination),
    };
    let retention = p.config.get(retention)?.required()?;
    let low = retention.get(R::MIN_DAYS)?.required()?;
    let high = retention.get(R::MAX_DAYS)?.required()?;
    valid((low..=high).contains(&p.days))?;
    let days = number(s, "retention_days")?;
    if let Some(v) = p.previous {
        verified(s, v, Some("data_source_id"))?;
        observed(v.get(D::TYPE_)?, signal.label())?;
        same(v.get(D::ORIGIN)?.required()?.inspect(|x| x == "scaleway")? == field.is_empty())?;
        let prior = v.get(D::RETENTION_DAYS)?.required()?;
        consent(p.discard_history == (p.days < prior))?;
        same(days.unwrap_or(u64::from(prior)) == u64::from(p.days))?;
        if s.get("name").is_none() {
            observed(v.get(D::NAME)?, p.name)?;
        }
    } else {
        consent(!field.is_empty() && !p.discard_history)?;
        same(days == Some(u64::from(p.days)))?;
        bind(s, "type", signal.label())?;
    }
    if s.get("name").is_some() {
        bind(s, "name", p.name)?;
    }
    let mut supplied = None;
    for key in ["metrics_limits", "logs_limits", "traces_limits"] {
        if s.get(key).is_some() {
            if field != key {
                return Err(ContractError::Combination);
            }
            let details = object(s, key)?;
            valid(!details.fields.is_empty())?;
            supplied = Some(details);
        }
    }
    let input = |k| {
        supplied
            .map(|s| number(s, k))
            .transpose()
            .map(Option::flatten)
    };
    let bounds = |field| p.config.get(field)?.required();
    match p.limits {
        Limits::Product(_) => Ok(()),
        Limits::Metrics(rate, count) => {
            use r::DataSourceMetricsLimits as M;
            let old = p
                .previous
                .map(|v| v.get(D::METRICS_LIMITS)?.required())
                .transpose()?;
            limit(
                bounds(C::CUSTOM_METRICS_INGESTION_RATE_LIMIT_SAMPLES_PER_SECOND)?,
                rate,
                input(SAMPLES)?,
                old.as_ref()
                    .map(|x| {
                        x.get(M::INGESTION_RATE_LIMIT_SAMPLES_PER_SECOND)?
                            .required()
                    })
                    .transpose()?,
            )?;
            limit(
                bounds(C::CUSTOM_METRICS_MAX_SERIES)?,
                u64::from(count),
                input(SERIES)?,
                old.map(|x| x.get(M::MAX_SERIES)?.required())
                    .transpose()?
                    .map(u64::from),
            )
        }
        Limits::Logs(rate) => limit(
            bounds(C::CUSTOM_LOGS_INGESTION_RATE_LIMIT_BYTES_PER_SECOND)?,
            rate,
            input(BYTES)?,
            p.previous
                .map(|v| {
                    v.get(D::LOGS_LIMITS)?
                        .required()?
                        .get(r::DataSourceLogsLimits::INGESTION_RATE_LIMIT_BYTES_PER_SECOND)?
                        .required()
                })
                .transpose()?,
        ),
        Limits::Traces(rate) => limit(
            bounds(C::CUSTOM_TRACES_INGESTION_RATE_LIMIT_BYTES_PER_SECOND)?,
            rate,
            input(BYTES)?,
            p.previous
                .map(|v| {
                    v.get(D::TRACES_LIMITS)?
                        .required()?
                        .get(r::DataSourceTracesLimits::INGESTION_RATE_LIMIT_BYTES_PER_SECOND)?
                        .required()
                })
                .transpose()?,
        ),
    }
}

pub(super) fn request(s: Subject<'_>, op: &str, a: Action<'_>) -> Result<()> {
    match (op, a) {
        ("GetConfig", Action::Inspect) => Ok(()),
        ("GetDataSource", Action::Get(id)) => bind(s, "data_source_id", id.as_str()),
        ("ListDataSources", Action::Inspect) => {
            valid(text(s, "origin")? != Some("unknown_origin"))?;
            if s.get("types").is_some() {
                let types = items(s, "types")?;
                text_array(types, 3, 16)?;
                valid(!types.is_empty())?;
                for t in types {
                    kind(t.text()?)?;
                }
            }
            Ok(())
        }
        ("CreateDataSource" | "UpdateDataSource", Action::Source(p)) => {
            consent(p.previous.is_some() == (op == "UpdateDataSource"))?;
            settings(s, p)
        }
        ("DeleteDataSource", Action::EraseSource(v)) => {
            verified(s, v, Some("data_source_id"))?;
            consent(
                v.get(D::ORIGIN)?
                    .required()?
                    .inspect(|x| matches!(x, "external" | "custom"))?,
            )
        }
        _ => Err(ContractError::Intent),
    }
}

fn limits(v: &Value, t: CockpitKind) -> Result<Option<Limits>> {
    if let Some(m) = optional(v, "metrics_limits")? {
        same(t == CockpitKind::Metrics)?;
        Ok(Some(Limits::Metrics(
            get_num(m, SAMPLES)?,
            u32::try_from(get_num(m, SERIES)?).map_err(|_| ContractError::Value)?,
        )))
    } else if let Some(l) = optional(v, "logs_limits")? {
        same(t == CockpitKind::Logs)?;
        Ok(Some(Limits::Logs(get_num(l, BYTES)?)))
    } else if let Some(l) = optional(v, "traces_limits")? {
        same(t == CockpitKind::Traces)?;
        Ok(Some(Limits::Traces(get_num(l, BYTES)?)))
    } else {
        Ok(None)
    }
}

// Product limits are not editable. If the service reports them, a
// retention-only PATCH must not silently change them.
fn retained(view: &View<'_, D>) -> Result<Option<Limits>> {
    if let Presence::Value(m) = view.get(D::METRICS_LIMITS)? {
        return Ok(Some(Limits::Metrics(
            m.get(r::DataSourceMetricsLimits::INGESTION_RATE_LIMIT_SAMPLES_PER_SECOND)?
                .required()?,
            m.get(r::DataSourceMetricsLimits::MAX_SERIES)?.required()?,
        )));
    }
    if let Presence::Value(l) = view.get(D::LOGS_LIMITS)? {
        return Ok(Some(Limits::Logs(
            l.get(r::DataSourceLogsLimits::INGESTION_RATE_LIMIT_BYTES_PER_SECOND)?
                .required()?,
        )));
    }
    Ok(None)
}

fn row(s: Subject<'_>, v: &Value, a: Action<'_>) -> Result<()> {
    regional(s, v)?;
    v.required("project_id")?;
    identity(s, v, "data_source_id")?;
    let id = v.required("id")?;
    srn(s, v, "data-sources", id, None)?;
    let t = v.required("type")?.with_text(kind)??;
    id.with_text(|id| {
        v.required("url")?
            .with_text(|url| urls::source(url, region(s)?, t, Some(id), project(s)?))?
    })??;
    let origin = v.required("origin")?;
    valid(origin.with_text(|x| matches!(x, "external" | "scaleway" | "custom"))?)?;
    let product = origin.with_text(|x| x == "scaleway")?;
    valid(!product || t != CockpitKind::Traces)?;
    echo_input(s, v, "origin")?;
    if s.get("types").is_some() {
        same(items(s, "types")?.iter().any(|e| e.text() == Ok(t.label())))?;
    }
    check_text(v, "name", 255)?;
    v.required("synchronized_with_grafana")?.boolean()?;
    let days = get_num(v, "retention_days")?;
    valid(days > 0)?;
    let applied = limits(v, t)?;
    if let Action::Source(p) = a {
        equal(v.required("name")?, p.name)?;
        if let Some(previous) = p.previous {
            previous
                .get(D::ORIGIN)?
                .required()?
                .inspect(|x| equal(origin, x))??;
        } else {
            same(!product)?;
        }
        same(days == u64::from(p.days))?;
        match p.limits {
            Limits::Product(expected) => {
                same(
                    t == expected
                        && applied == retained(p.previous.ok_or(ContractError::Missing)?)?,
                )?;
            }
            other => same(applied == Some(other))?,
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, op: &str, v: &Value, a: Action<'_>) -> Result<()> {
    match op {
        "GetConfig" => config(v),
        "ListDataSources" => each(v, "data_sources", "id", 100, |item| row(s, item, a)),
        "CreateDataSource" | "GetDataSource" | "UpdateDataSource" => row(s, v, a),
        _ => Err(ContractError::Route),
    }
}
