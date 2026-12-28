use super::*;
use crate::{endpoint::ReturnedUrl, identity::ResourceName};

const SOURCES: [&str; 3] = ["cron_config", "sqs_config", "nats_config"];

fn method(v: &str) -> Result<()> {
    valid(matches!(v, "get" | "post" | "put" | "patch" | "delete"))
}

fn header(key: &str, value: &str) -> Result<()> {
    text(value, 128)?;
    valid(
        (key.eq_ignore_ascii_case("Content-Type") || key.eq_ignore_ascii_case("Accept"))
            && matches!(
                value,
                "application/json" | "text/plain" | "application/octet-stream"
            ),
    )
}

fn sqs(
    s: Subject<'_>,
    region: &str,
    endpoint: &str,
    url: &str,
    review: Option<TriggerSource<'_>>,
) -> Result<()> {
    let location = match region {
        "fr-par" => Region::FrPar,
        "nl-ams" => Region::NlAms,
        _ => return Err(ContractError::Scope),
    };
    let (_, queue) = url.rsplit_once('/').ok_or(ContractError::Value)?;
    hooks::queue(queue)?;
    if let Some(review) = review {
        confirm(matches!(review,TriggerSource::Sqs(q,r) if queue==q&&location==r))?;
    }
    let project = s.account().project().ok_or(ContractError::Scope)?;
    let dest = Destination::sqs(project, location).map_err(|_| ContractError::Scope)?;
    ReturnedUrl::new(endpoint)
        .and_then(|v| v.verify_base(dest))
        .map_err(|_| ContractError::Scope)?;
    let mut buffer = [0; 160];
    let expected = dest
        .queue_target(
            ResourceName::new(queue).map_err(|_| ContractError::Value)?,
            &mut buffer,
        )
        .map_err(|_| ContractError::Value)?;
    ReturnedUrl::new(url)
        .and_then(|v| v.verify_target(expected))
        .map_err(|_| ContractError::Scope)
}

fn nats(subject: &str, server: &str, review: Option<TriggerSource<'_>>) -> Result<()> {
    hooks::subject(subject)?;
    let region = match server {
        "nats://nats.mnq.fr-par.scaleway.com:4222" => Region::FrPar,
        "nats://nats.mnq.nl-ams.scaleway.com:4222" => Region::NlAms,
        _ => return Err(ContractError::Scope),
    };
    if let Some(review) = review {
        confirm(matches!(review,TriggerSource::Nats(v,r) if v==subject&&r==region))?;
    }
    Ok(())
}

pub(super) fn check(s: Subject<'_>, decision: ContainerChange<'_>) -> Result<()> {
    let (to, source, create) = match (s.path("trigger_id"), decision) {
        (None, ContainerChange::CreateTrigger(container, name, to, source)) => {
            target(s, "container_id", container)?;
            confirm(required(s, "name")? == name)?;
            (to, source, true)
        }
        (Some(_), ContainerChange::UpdateTrigger(trigger, _, to, source)) => {
            target(s, "trigger_id", trigger)?;
            (to, source, false)
        }
        _ => return Err(ContractError::Intent),
    };
    probes::path(to.path)?;
    method(to.method)?;
    if create || s.get("destination_config").is_some() {
        let dest = nested(s, "destination_config")?;
        confirm(
            required(dest, "http_path")? == to.path && required(dest, "http_method")? == to.method,
        )?;
    }
    let source_field = match source {
        TriggerSource::Cron(schedule, zone) => {
            hooks::cron(schedule)?;
            timezone(zone)?;
            "cron_config"
        }
        TriggerSource::Sqs(queue, region) => {
            hooks::queue(queue)?;
            valid(matches!(region, Region::FrPar | Region::NlAms))?;
            "sqs_config"
        }
        TriggerSource::Nats(subject, region) => {
            hooks::subject(subject)?;
            valid(matches!(region, Region::FrPar | Region::NlAms))?;
            "nats_config"
        }
    };
    if !create && SOURCES.iter().all(|k| s.get(k).is_none()) {
        return Ok(());
    }
    choice(s, &SOURCES)?;
    confirm(s.get(source_field).is_some())?;
    let item = nested(s, source_field)?;
    match source {
        TriggerSource::Cron(schedule, zone) => {
            confirm(
                required(item, "schedule")? == schedule && required(item, "timezone")? == zone,
            )?;
            if let Some(v) = optional(item, "body")? {
                environment::value(v)?;
            }
            if let Some(Part::Map(headers)) = item.get("headers") {
                bound(headers.len(), 2)?;
                for (i, (k, v)) in headers.iter().enumerate() {
                    if headers
                        .iter()
                        .take(i)
                        .any(|(p, _)| p.eq_ignore_ascii_case(k))
                    {
                        return Err(ContractError::Duplicate);
                    }
                    header(k, v.text()?)?;
                }
            }
        }
        TriggerSource::Sqs(..) => {
            sqs(
                s,
                required(item, "region")?,
                required(item, "endpoint")?,
                required(item, "queue_url")?,
                Some(source),
            )?;
            if create
                || item.get("access_key_id").is_some()
                || item.get("secret_access_key").is_some()
            {
                text(required(item, "access_key_id")?, 128)?;
                text(required(item, "secret_access_key")?, 4096)?;
            }
        }
        TriggerSource::Nats(..) => {
            let [server] = array(item, "server_urls")? else {
                return Err(ContractError::Combination);
            };
            nats(required(item, "subject")?, server.text()?, Some(source))?;
            if create || item.get("credentials_file_content").is_some() {
                let file = required(item, "credentials_file_content")?;
                valid(!file.trim().is_empty())?;
                environment::value(file)?;
            }
        }
    }
    Ok(())
}

pub(super) fn response(
    s: Subject<'_>,
    data: &Value,
    decision: Option<ContainerChange<'_>>,
) -> Result<()> {
    result::entity(s, data, "trigger_id", "triggers")?;
    result::state(data)?;
    result::name_field(s, data)?;
    result::parent(s, data, "container_id")?;
    result::list_text(s, data, "tags")?;
    let dest = data.required("destination_config")?;
    dest.required("http_path")?.with_text(probes::path)??;
    dest.required("http_method")?.with_text(method)??;
    let review = match decision {
        Some(
            ContainerChange::CreateTrigger(container, _, to, source)
            | ContainerChange::UpdateTrigger(_, container, to, source),
        ) => {
            equal(data.required("container_id")?, container.as_str())?;
            equal(dest.required("http_path")?, to.path)?;
            equal(dest.required("http_method")?, to.method)?;
            Some(source)
        }
        None => None,
        _ => return Err(ContractError::Intent),
    };
    let mut single = None;
    for key in SOURCES {
        if let Some(row) = result::present(data, key)? {
            if single.is_some() {
                return Err(ContractError::Combination);
            }
            single = Some((key, row));
        }
    }
    let (key, item) = single.ok_or(ContractError::Missing)?;
    let kind = key.strip_suffix("_config").ok_or(ContractError::Value)?;
    equal(data.required("source_type")?, kind)?;
    if let Some(filter) = optional(s, "trigger_type")? {
        scope(kind == filter)?;
    }
    for key in ["secret_access_key", "credentials_file_content"] {
        valid(item.get(key)?.is_none() && data.get(key)?.is_none())?;
    }
    match kind {
        "cron" => cron_result(s, item, review)?,
        "nats" => {
            let [server] = item.required("server_urls")?.array()? else {
                return Err(ContractError::Combination);
            };
            item.required("subject")?
                .with_text(|subject| server.with_text(|url| nats(subject, url, review)))???
        }
        "sqs" => {
            let access = item.required("access_key_id")?;
            access.with_text(|v| text(v, 128))??;
            if s.get(key).is_some() {
                result::returned(nested(s, key)?, item, "access_key_id")?;
            }
            let endpoint = item.required("endpoint")?;
            let url = item.required("queue_url")?;
            item.required("region")?.with_text(|region| {
                endpoint.with_text(|host| url.with_text(|url| sqs(s, region, host, url, review)))
            })????
        }
        _ => return Err(ContractError::Value),
    }
    Ok(())
}

fn cron_result(s: Subject<'_>, item: &Value, review: Option<TriggerSource<'_>>) -> Result<()> {
    let schedule = item.required("schedule")?;
    let zone = item.required("timezone")?;
    schedule.with_text(hooks::cron)??;
    zone.with_text(timezone)??;
    if let Some(review) = review {
        let TriggerSource::Cron(value, tz) = review else {
            return Err(ContractError::Intent);
        };
        equal(schedule, value)?;
        equal(zone, tz)?;
    }
    if let Some(body) = result::present(item, "body")? {
        body.with_text(environment::value)??;
    }
    let headers = result::present(item, "headers")?;
    let mut seen = [false; 2];
    if let Some(headers) = headers {
        output::visit(headers, |k, v| {
            v.with_text(|value| header(k, value))??;
            let index = usize::from(k.eq_ignore_ascii_case("Accept"));
            let old = seen.get_mut(index).ok_or(ContractError::Limit)?;
            if *old {
                return Err(ContractError::Duplicate);
            }
            *old = true;
            Ok(())
        })?;
    }
    if s.get("cron_config").is_some() {
        let input = nested(s, "cron_config")?;
        result::returned(input, item, "body")?;
        if let Some(Part::Map(expected)) = input.get("headers") {
            scope(expected.len() == seen.iter().filter(|v| **v).count())?;
            for (k, v) in expected {
                echo(headers.ok_or(ContractError::Missing)?.required(k)?, v)?;
            }
        }
    }
    Ok(())
}
