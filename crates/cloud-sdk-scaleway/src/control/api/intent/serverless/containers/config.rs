use super::*;

fn supplied(s: Subject<'_>, field: &str) -> Result<Option<u64>> {
    s.get(field)
        .map(|p| u64::try_from(p.integer()?).map_err(|_| ContractError::Value))
        .transpose()
}

pub(super) fn check(
    s: Subject<'_>,
    ga: bool,
    review: &ContainerPolicy<'_>,
    create: bool,
) -> Result<()> {
    functions::policy(s, review.settings, create)?;
    let source = optional(s, image_field(ga))?;
    if let Some(value) = source {
        image::reference(s, value)?;
    }
    confirm(review.image == source)?;
    let cpu = if ga { "mvcpu_limit" } else { "cpu_limit" };
    let storage = if ga {
        "local_storage_limit_bytes"
    } else {
        "local_storage_limit"
    };
    let https = if create {
        "https_connections_only"
    } else {
        "https_connection_only"
    };
    confirm(
        number(s, cpu)? == review.cpu
            && supplied(s, storage)? == review.storage
            && supplied(s, "memory_limit_bytes")? == review.memory_bytes
            && flag(s, https)? == review.https
            && flag(s, "enable_private_endpoint")? == review.private_endpoint
            && flag(s, "enable_default_public_endpoint")? == review.default_public,
    )?;
    if review.private_endpoint == Some(true) && review.settings.network.is_none() {
        return Err(ContractError::Combination);
    }
    if let Some(v) = review.cpu {
        valid((1..=16_000).contains(&v))?;
    }
    if let Some(v) = review.memory_bytes {
        valid((134_217_728..=34_359_738_368).contains(&v))?;
    }
    if let Some(v) = review.storage {
        valid(v <= if ga { 1_099_511_627_776 } else { 1_048_576 })?;
    }
    if let Some(port) = number(s, "port")? {
        valid((1..=65535).contains(&port))?;
    }
    if let Some(protocol) = optional(s, "protocol")? {
        valid(matches!(protocol, "http1" | "h2c"))?;
    }
    if let Some(sandbox) = optional(s, "sandbox")? {
        valid(matches!(sandbox, "v1" | "v2"))?;
    }
    for key in ["command", "args"] {
        image::argv(s, key)?;
    }
    probes::check(s)
}

pub(super) fn response(s: Subject<'_>, data: &Value, ga: bool, state: Deployment) -> Result<()> {
    functions::settings(s, data)?;
    for field in [
        "memory_limit_bytes",
        "mvcpu_limit",
        "local_storage_limit_bytes",
        "protocol",
        "port",
        "sandbox",
        "memory_limit",
        "cpu_limit",
        "local_storage_limit",
        "http_option",
        "max_concurrency",
    ] {
        result::returned(s, data, field)?;
    }
    for field in ["command", "args"] {
        image::observed_args(s, data, field)?;
    }
    for (field, lower, upper) in [
        ("port", 1, 65535),
        ("memory_limit_bytes", 134_217_728, 34_359_738_368),
        ("memory_limit", 128, 4096),
        ("mvcpu_limit", 1, 16_000),
        ("cpu_limit", 1, 16_000),
        ("local_storage_limit_bytes", 0, 1_099_511_627_776),
        ("local_storage_limit", 0, 1_048_576),
        ("max_concurrency", 1, 10_000),
    ] {
        if let Some(value) = result::present(data, field)? {
            valid((lower..=upper).contains(&validation::unsigned(value)?))?;
        }
    }
    if ga {
        for field in ["https_connections_only", "https_connection_only"] {
            if let Some(expected) = flag(s, field)? {
                scope(data.required("https_connections_only")?.boolean()? == expected)?;
            }
        }
        if let Some(enabled) = flag(s, "enable_default_public_endpoint")? {
            scope(
                data.required("default_public_endpoint_enabled")?
                    .boolean()?
                    == enabled,
            )?;
        }
        for label in ["public_endpoint", "private_endpoint"] {
            let value = result::present(data, label)?;
            let populated = if let Some(v) = value {
                v.with_text(|v| {
                    if v.is_empty() {
                        return Ok::<_, ContractError>(false);
                    }
                    let name = v.strip_prefix("https://").ok_or(ContractError::Value)?;
                    host(name.strip_suffix('/').unwrap_or(name))?;
                    crate::endpoint::ReturnedUrl::new(v).map_err(|_| ContractError::Value)?;
                    Ok(true)
                })??
            } else {
                false
            };
            if label == "private_endpoint"
                && state == Deployment::Ready
                && let Some(enabled) = flag(s, "enable_private_endpoint")?
            {
                scope(enabled == populated)?;
            }
        }
    } else if let Some(v) = result::present(data, "domain_name")? {
        v.with_text(|value| {
            if value.is_empty() {
                Ok(())
            } else {
                host(value)
            }
        })??;
    }
    probes::response(s, data)
}
