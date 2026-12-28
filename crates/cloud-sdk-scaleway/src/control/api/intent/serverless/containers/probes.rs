use super::*;
use cloud_sdk::transport::RequestTarget;

const LIMITS: [(&str, u32); 3] = [
    ("concurrent_requests_threshold", 10000),
    ("cpu_usage_threshold", 100),
    ("memory_usage_threshold", 100),
];
const PROBES: [&str; 3] = ["liveness_probe", "startup_probe", "health_check"];

pub(super) fn path(value: &str) -> Result<()> {
    text(value, 1024)?;
    RequestTarget::new(value).map_err(|_| ContractError::Value)?;
    valid(
        !value.contains("//")
            && !value.contains(['%', '?', '#', '\\'])
            && !value.split('/').any(|v| matches!(v, "." | "..")),
    )
}

pub(super) fn check(s: Subject<'_>) -> Result<()> {
    if let Some(limit) = number(s, "max_concurrency")? {
        valid((1..=10000).contains(&limit))?;
        if s.get("scaling_option").is_some() {
            return Err(ContractError::Combination);
        }
    }
    if s.get("scaling_option").is_some() {
        let config = nested(s, "scaling_option")?;
        valid(!config.fields.is_empty())?;
        for (field, upper) in LIMITS {
            if let Some(value) = number(config, field)? {
                valid((1..=upper).contains(&value))?;
            }
        }
    }
    for field in PROBES {
        if s.get(field).is_none() {
            continue;
        }
        let settings = nested(s, field)?;
        choice(settings, &["http", "tcp"])?;
        if settings.get("http").is_some() {
            path(required(nested(settings, "http")?, "path")?)?;
        }
        if let Some(limit) = number(settings, "failure_threshold")? {
            valid((1..=100).contains(&limit))?;
        }
        let interval = optional(settings, "interval")?
            .map(|v| timeout(v, 3600))
            .transpose()?;
        if let Some(value) = optional(settings, "timeout")? {
            let duration = timeout(value, 3600)?;
            valid(interval.is_none_or(|v| duration <= v))?;
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, data: &Value) -> Result<()> {
    if let Some(scale) = result::present(data, "scaling_option")? {
        for (field, upper) in LIMITS {
            if let Some(value) = result::present(scale, field)? {
                valid((1..=u64::from(upper)).contains(&validation::unsigned(value)?))?;
            }
            if s.get("scaling_option").is_some() {
                result::returned(nested(s, "scaling_option")?, scale, field)?;
            }
        }
    } else if s.get("scaling_option").is_some() {
        return Err(ContractError::Missing);
    }
    for field in PROBES {
        let Some(probe) = result::present(data, field)? else {
            if s.get(field).is_some() {
                return Err(ContractError::Missing);
            }
            continue;
        };
        hooks::choice_fields(probe, "http", "tcp")?;
        if let Some(limit) = result::present(probe, "failure_threshold")? {
            valid((1..=100).contains(&validation::unsigned(limit)?))?;
        }
        let duration = |name: &str| -> Result<Option<Duration>> {
            result::present(probe, name)?
                .map(|v| v.with_text(|v| timeout(v, 3600))?)
                .transpose()
        };
        if let (Some(period), Some(limit)) = (duration("interval")?, duration("timeout")?) {
            valid(limit <= period)?;
        }
        let http = result::present(probe, "http")?;
        if let Some(http) = http {
            http.required("path")?.with_text(path)??;
        }
        if s.get(field).is_some() {
            let input = nested(s, field)?;
            scope(input.get("http").is_some() == http.is_some())?;
            if let Some(http) = http {
                result::returned(nested(input, "http")?, http, "path")?;
            }
            result::returned(input, probe, "failure_threshold")?;
            for key in ["interval", "timeout"] {
                result::duration(input, probe, key, 3600)?;
            }
        }
    }
    Ok(())
}
