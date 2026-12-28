use super::*;

mod events;
mod schedule;
pub(super) use events::{queue, subject};
pub(super) use schedule::cron;

pub(super) fn namespace(s: Subject<'_>, track: Track, op: &str) -> Result<()> {
    match op {
        "ListNamespaces" => return required(s, "project_id").map(|_| ()),
        "GetNamespace" => return Ok(()),
        _ => {}
    }
    match (op, *approval(s, track)?) {
        ("CreateNamespace", Change::CreateNamespace(review, env)) => {
            confirm(required(s, "name")? == review)?;
            environment::request(s, env, true)
        }
        ("UpdateNamespace", Change::UpdateNamespace(id, state, env)) => {
            target(s, "namespace_id", id)?;
            confirm(state == Deployment::Ready)?;
            environment::request(s, env, false)
        }
        ("DeleteNamespace", Change::DeleteNamespace(id, state)) => {
            target(s, "namespace_id", id)?;
            confirm(matches!(state, Deployment::Ready | Deployment::Failed))
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn namespace_result(s: Subject<'_>, data: &Value) -> Result<()> {
    result::entity(s, data, "namespace_id", "namespaces")?;
    result::project(s, data)?;
    result::state(data)?;
    result::name_field(s, data)?;
    result::returned(s, data, "description")?;
    result::list_text(s, data, "tags")?;
    if let Some(registry) = result::present(data, "registry_namespace_id")? {
        registry.with_text(id)??;
    }
    if let Some(endpoint) = result::present(data, "registry_endpoint")? {
        endpoint.with_text(|v| -> Result<()> {
            if v.is_empty() {
                return Ok(());
            }
            text(v, 512)?;
            let rest = v.strip_prefix("https://").unwrap_or(v);
            let (registry, namespace) = rest.split_once('/').unwrap_or((rest, "default"));
            name(namespace)?;
            image::origin(s, registry, namespace)
        })??;
    }
    environment::response(s, data)
}

pub(super) fn request(s: Subject<'_>, track: Track, op: &str, workload: &str) -> Result<()> {
    match op {
        "ListCrons" | "ListDomains" | "GetCron" | "GetDomain" | "GetTrigger" | "GetToken" => {
            return Ok(());
        }
        "ListTokens" => return choice(s, &[workload, "namespace_id"]),
        "ListTriggers" => return choice(s, &[workload, "namespace_id", "project_id"]),
        "GetNamespace" | "ListNamespaces" | "CreateNamespace" | "UpdateNamespace"
        | "DeleteNamespace" => return namespace(s, track, op),
        "CreateCron" | "UpdateCron" | "DeleteCron" | "CreateDomain" | "DeleteDomain"
        | "CreateToken" | "DeleteToken" | "CreateTrigger" | "UpdateTrigger" | "DeleteTrigger" => {}
        _ => return Err(ContractError::Route),
    }
    match (op, *approval(s, track)?) {
        ("CreateCron", Change::CreateCron(id, expression)) => {
            target(s, workload, id)?;
            schedule::check(s, Some(expression))
        }
        ("UpdateCron", Change::UpdateCron(id, to, expression)) => {
            target(s, "cron_id", id)?;
            if s.get(workload).is_some() {
                target(s, workload, to)?;
            }
            schedule::check(s, expression)
        }
        ("DeleteCron", Change::DeleteCron(id)) => target(s, "cron_id", id),
        ("CreateDomain", Change::CreateDomain(id, hostname)) => {
            target(s, workload, id)?;
            host(required(s, "hostname")?)?;
            confirm(required(s, "hostname")? == hostname)
        }
        ("DeleteDomain", Change::DeleteDomain(id)) => target(s, "domain_id", id),
        ("CreateToken", Change::CreateToken(recipient, now, until)) => {
            choice(s, &[workload, "namespace_id"])?;
            match recipient {
                Recipient::Workload(id) => target(s, workload, id)?,
                Recipient::Namespace(id) => target(s, "namespace_id", id)?,
            }
            confirm(now < until && Timestamp::parse(required(s, "expires_at")?)? == until)
        }
        ("DeleteToken", Change::DeleteToken(id)) => target(s, "token_id", id),
        ("CreateTrigger", Change::CreateTrigger(id, source)) => {
            target(s, workload, id)?;
            events::check(s, source)
        }
        ("UpdateTrigger", Change::UpdateTrigger(id)) => target(s, "trigger_id", id),
        ("DeleteTrigger", Change::DeleteTrigger(id)) => target(s, "trigger_id", id),
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn response(
    s: Subject<'_>,
    track: Track,
    op: &str,
    data: &Value,
    workload: &str,
) -> Result<()> {
    match op {
        "ListNamespaces" => result::page(data, "namespaces", |v| namespace_result(s, v)),
        "CreateNamespace" | "GetNamespace" | "UpdateNamespace" | "DeleteNamespace" => {
            namespace_result(s, data)
        }
        "ListCrons" => result::page(data, "crons", |v| cron_result(s, v, workload)),
        "CreateCron" | "GetCron" | "UpdateCron" | "DeleteCron" => {
            cron_result(s, data, workload)?;
            if op == "UpdateCron"
                && let Change::UpdateCron(_, to, _) = approval(s, track)?
            {
                equal(data.required(workload)?, to.as_str())?;
            }
            Ok(())
        }
        "ListTokens" => result::page(data, "tokens", |v| token(s, v, workload, false)),
        "GetToken" | "CreateToken" | "DeleteToken" => token(s, data, workload, op == "CreateToken"),
        "ListDomains" => result::page(data, "domains", |v| domain(s, v, workload)),
        "GetDomain" | "CreateDomain" | "DeleteDomain" => domain(s, data, workload),
        "ListTriggers" => result::page(data, "triggers", |v| events::result(s, v, workload)),
        "CreateTrigger" | "UpdateTrigger" | "DeleteTrigger" | "GetTrigger" => {
            events::result(s, data, workload)
        }
        _ => Err(ContractError::Route),
    }
}

fn cron_result(s: Subject<'_>, data: &Value, workload: &str) -> Result<()> {
    result::entity(s, data, "cron_id", "crons")?;
    result::state(data)?;
    result::parent(s, data, workload)?;
    data.required("schedule")?.with_text(cron)??;
    result::returned(s, data, "schedule")?;
    result::returned(s, data, "name")
}

fn token(s: Subject<'_>, data: &Value, workload: &str, issued: bool) -> Result<()> {
    result::entity(s, data, "token_id", "tokens")?;
    result::state(data)?;
    choice_fields(data, workload, "namespace_id")?;
    for field in [workload, "namespace_id"] {
        if result::present(data, field)?.is_some() {
            result::parent(s, data, field)?;
        } else {
            scope(s.get(field).is_none())?;
        }
    }
    if issued {
        let expiry = data.required("expires_at")?.with_text(Timestamp::parse)??;
        scope(expiry == Timestamp::parse(required(s, "expires_at")?)?)?;
        data.required("token")?.with_text(|v| text(v, 16384))??;
    }
    Ok(())
}

pub(super) fn choice_fields(data: &Value, a: &str, b: &str) -> Result<()> {
    if result::present(data, a)?.is_some() == result::present(data, b)?.is_some() {
        return Err(ContractError::Combination);
    }
    Ok(())
}

pub(super) fn domain(s: Subject<'_>, data: &Value, workload: &str) -> Result<()> {
    result::entity(s, data, "domain_id", "domains")?;
    result::state(data)?;
    result::parent(s, data, workload)?;
    data.required("hostname")?.with_text(host)??;
    if let Some(url) = result::present(data, "url")? {
        url.with_text(|v| {
            if v.is_empty() {
                Ok(())
            } else {
                crate::endpoint::ReturnedUrl::new(v)
                    .map(|_| ())
                    .map_err(|_| ContractError::Value)
            }
        })??;
    }
    result::returned(s, data, "hostname")
}
