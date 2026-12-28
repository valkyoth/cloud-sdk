use super::*;

pub(super) fn request(s: Subject<'_>, track: Track, op: &str) -> Result<()> {
    match op {
        "GetFunction" | "ListFunctions" => return Ok(()),
        "GetFunctionUploadURL" | "GetFunctionDownloadURL" => {
            return archive::check(s, op, *approval(s, track)?);
        }
        "CreateFunction" | "UpdateFunction" | "DeployFunction" | "DeleteFunction" => {}
        _ => return hooks::request(s, track, op, "function_id"),
    }
    let (review, create) = match (op, *approval(s, track)?) {
        ("CreateFunction", Change::CreateFunction(namespace, name, runtime, policy)) => {
            target(s, "namespace_id", namespace)?;
            confirm(required(s, "name")? == name && required(s, "runtime")? == runtime)?;
            (policy, true)
        }
        ("UpdateFunction", Change::UpdateFunction(existing, redeploy, policy)) => {
            workload(s, "function_id", existing)?;
            deployment(s, redeploy)?;
            (policy, false)
        }
        ("DeleteFunction", Change::DeleteFunction(existing))
        | ("DeployFunction", Change::DeployFunction(existing)) => {
            return workload(s, "function_id", existing);
        }
        _ => return Err(ContractError::Intent),
    };
    if let Some(value) = optional(s, "runtime")? {
        valid(value != "unknown_runtime")?;
    }
    if let Some(value) = optional(s, "sandbox")? {
        valid(matches!(value, "v1" | "v2"))?;
    }
    if let Some(value) = optional(s, "handler")? {
        handler(value)?;
    }
    policy(s, review, create)
}

pub(super) fn workload(s: Subject<'_>, field: &str, existing: Workload<'_>) -> Result<()> {
    target(s, field, existing.id)?;
    confirm(matches!(
        existing.state,
        Deployment::Created | Deployment::Ready | Deployment::Failed
    ))
}

pub(super) fn deployment(s: Subject<'_>, review: Redeploy) -> Result<()> {
    let choice = match flag(s, "redeploy")? {
        None => Redeploy::Automatic,
        Some(true) => Redeploy::Now,
        Some(false) => Redeploy::StageOnly,
    };
    confirm(choice == review)
}

fn handler(value: &str) -> Result<()> {
    text(value, 256)?;
    valid(value.split('/').all(|segment| {
        !matches!(segment, "" | "." | "..")
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    }))
}

pub(super) fn policy(s: Subject<'_>, review: Policy<'_>, create: bool) -> Result<()> {
    let min = number(s, "min_scale")?;
    let max = number(s, "max_scale")?;
    let memory = number(s, "memory_limit")?;
    confirm(
        min == review.minimum
            && max == review.maximum
            && memory == review.memory
            && optional(s, "timeout")? == review.timeout
            && optional(s, "privacy")? == review.privacy
            && optional(s, "http_option")? == review.http
            && optional(s, "private_network_id")? == review.network.map(ResourceId::as_str),
    )?;
    let upper = max.unwrap_or(if create { 20 } else { 100 });
    valid((1..=100).contains(&upper) && min.unwrap_or(0) <= upper)?;
    if let Some(memory) = memory {
        valid((128..=4096).contains(&memory))?;
    }
    if let Some(ttl) = review.timeout {
        timeout(ttl, 3600)?;
    }
    if let Some(privacy) = review.privacy {
        valid(matches!(privacy, "public" | "private"))?;
    }
    if let Some(mode) = review.http {
        valid(matches!(mode, "redirected" | "enabled"))?;
    }
    environment::request(s, review.environment, create)
}

pub(super) fn response(s: Subject<'_>, track: Track, op: &str, data: &Value) -> Result<()> {
    match op {
        "GetFunctionUploadURL" | "GetFunctionDownloadURL" => archive::response(s, data),
        "ListFunctionRuntimes" => runtimes(data),
        "ListFunctions" => result::page(data, "functions", |item| function(s, item)),
        "GetFunction" | "CreateFunction" | "DeployFunction" | "UpdateFunction"
        | "DeleteFunction" => {
            function(s, data)?;
            if matches!(op, "DeployFunction" | "UpdateFunction" | "DeleteFunction") {
                let existing = match approval(s, track)? {
                    Change::DeployFunction(existing)
                    | Change::UpdateFunction(existing, ..)
                    | Change::DeleteFunction(existing) => existing,
                    _ => return Err(ContractError::Intent),
                };
                equal(data.required("namespace_id")?, existing.namespace.as_str())?;
            }
            Ok(())
        }
        _ => hooks::response(s, track, op, data, "function_id"),
    }
}

fn function(s: Subject<'_>, data: &Value) -> Result<()> {
    result::entity(s, data, "function_id", "functions")?;
    result::name_field(s, data)?;
    result::parent(s, data, "namespace_id")?;
    result::state(data)?;
    data.required("runtime")?.with_text(|v| text(v, 64))??;
    if let Some(domain) = result::present(data, "domain_name")? {
        domain.with_text(|v| if v.is_empty() { Ok(()) } else { host(v) })??;
    }
    for field in [
        "runtime",
        "handler",
        "http_option",
        "sandbox",
        "memory_limit",
    ] {
        result::returned(s, data, field)?;
    }
    settings(s, data)
}

pub(super) fn settings(s: Subject<'_>, data: &Value) -> Result<()> {
    let lower = validation::unsigned(data.required("min_scale")?)?;
    let upper = validation::unsigned(data.required("max_scale")?)?;
    valid((1..=100).contains(&upper) && lower <= upper)?;
    data.required("privacy")?
        .with_text(|v| valid(matches!(v, "private" | "public")))??;
    for field in [
        "min_scale",
        "max_scale",
        "privacy",
        "private_network_id",
        "description",
    ] {
        result::returned(s, data, field)?;
    }
    if let Some(v) = result::present(data, "private_network_id")? {
        v.with_text(id)??;
    }
    result::duration(s, data, "timeout", 3600)?;
    result::list_text(s, data, "tags")?;
    environment::response(s, data)
}

fn runtimes(data: &Value) -> Result<()> {
    let list = result::collection(data, "runtimes", 256, true)?;
    for (i, item) in list.iter().enumerate() {
        let runtime = item.required("name")?;
        runtime.with_text(|v| text(v, 64))??;
        item.required("status")?.with_text(|v| text(v, 64))??;
        for previous in list.iter().take(i) {
            if result::same(runtime, previous.required("name")?)? {
                return Err(ContractError::Duplicate);
            }
        }
        if let Some(sample) = result::present(item, "code_sample")? {
            sample.with_text(|v| bound(v.len(), 65536))??;
        }
    }
    Ok(())
}
