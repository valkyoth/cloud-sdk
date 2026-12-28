use super::*;
use r::{ExporterDatadogDestination as Dog, ExporterOTLPDestination as Otlp};

fn key(value: &str) -> Result<()> {
    bound(value.len(), 4096)?;
    valid(!value.is_empty() && value.bytes().all(|b| b.is_ascii_graphic()))
}

fn header(name: &str, value: &str) -> Result<()> {
    label(name, 128)?;
    label(value, 4096)?;
    valid(
        name.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            && value.is_ascii()
            && value.trim() == value
            && ![
                "host",
                "connection",
                "content-length",
                "content-type",
                "content-encoding",
                "transfer-encoding",
                "te",
                "trailer",
                "upgrade",
                "proxy-authorization",
                "proxy-connection",
                "forwarded",
                "x-forwarded-host",
                "x-auth-token",
                "x-token",
                "x-scope-orgid",
                "cookie",
            ]
            .iter()
            .any(|k| name.eq_ignore_ascii_case(k)),
    )
}

fn fields<'a>(s: Subject<'a>, k: &str) -> Result<Option<Subject<'a>>> {
    if s.get(k).is_some() {
        let args = object(s, k)?;
        valid(!args.fields.is_empty())?;
        Ok(Some(args))
    } else {
        Ok(None)
    }
}

fn datadog(s: Subject<'_>, p: &ExportPlan<'_>, url: &str, replace: bool) -> Result<()> {
    urls::destination(url, true)?;
    consent(s.get("otlp_destination").is_none())?;
    let args = fields(s, "datadog_destination")?;
    let previous = p
        .previous
        .map(|v| v.get(E::DATADOG_DESTINATION))
        .transpose()?;
    let unchanged = if let Some(Presence::Value(old)) = previous {
        old.get(Dog::ENDPOINT)?.required()?.inspect(|x| x == url)?
    } else {
        false
    };
    if let Some(raw) = args.and_then(|m| m.get("endpoint")) {
        same(raw.text()? == url)?;
    } else {
        same(unchanged)?;
    }
    match args.and_then(|m| m.get("api_key")) {
        Some(raw) => {
            consent(replace)?;
            key(raw.text()?)
        }
        None => consent(!replace && unchanged),
    }
}

fn otlp(
    s: Subject<'_>,
    p: &ExportPlan<'_>,
    url: &str,
    headers: &[&str],
    replace: bool,
) -> Result<()> {
    urls::destination(url, false)?;
    consent(s.get("datadog_destination").is_none())?;
    let args = fields(s, "otlp_destination")?;
    let previous = p.previous.map(|v| v.get(E::OTLP_DESTINATION)).transpose()?;
    let old = match previous {
        Some(Presence::Value(v)) => Some(v),
        _ => None,
    };
    let unchanged = if let Some(v) = &old {
        v.get(Otlp::ENDPOINT)?.required()?.inspect(|x| x == url)?
    } else {
        false
    };
    if let Some(raw) = args.and_then(|m| m.get("endpoint")) {
        same(raw.text()? == url)?;
    } else {
        same(unchanged)?;
    }
    bound(headers.len(), 32)?;
    if let Some(Part::Map(pairs)) = args.and_then(|m| m.get("headers")) {
        consent(replace)?;
        same(pairs.len() == headers.len())?;
        for (i, (name, value)) in pairs.iter().enumerate() {
            header(name, value.text()?)?;
            same(headers.contains(name))?;
            if pairs
                .iter()
                .take(i)
                .any(|(prev, _)| name.eq_ignore_ascii_case(prev))
            {
                return Err(ContractError::Duplicate);
            }
        }
        Ok(())
    } else {
        consent(!replace)?;
        if let Some(v) = old {
            consent(unchanged)?;
            let mut count = 0usize;
            if let Presence::Value(entries) = v.get(Otlp::HEADERS)? {
                entries.visit(|name, _| {
                    same(headers.contains(&name))?;
                    count = count.saturating_add(1);
                    Ok(())
                })?;
            }
            same(count == headers.len())
        } else {
            consent(headers.is_empty() && p.previous.is_none())
        }
    }
}

pub(super) fn change(s: Subject<'_>, p: &ExportPlan<'_>) -> Result<()> {
    match p.target {
        ExportTarget::Datadog(url, replace) => datadog(s, p, url, replace),
        ExportTarget::Otlp(url, headers, replace) => otlp(s, p, url, headers, replace),
    }
}

fn returned_headers(map: Option<&Value>, approved: Option<&[&str]>) -> Result<()> {
    let mut count = 0usize;
    if let Some(entries) = map {
        output::visit(entries, |k, v| {
            count = count.saturating_add(1);
            bound(count, 32)?;
            v.with_text(|x| header(k, x))??;
            if let Some(names) = approved {
                same(names.contains(&k))?;
            }
            Ok(())
        })?;
        // Field names in the decoder are case-sensitive; HTTP names are not.
        output::visit(entries, |k, _| {
            output::visit(entries, |other, _| {
                if k != other && k.eq_ignore_ascii_case(other) {
                    return Err(ContractError::Duplicate);
                }
                Ok(())
            })
        })?;
    }
    if let Some(names) = approved {
        same(names.len() == count)?;
    }
    Ok(())
}

pub(super) fn returned(v: &Value, approved: Option<ExportTarget<'_>>) -> Result<()> {
    match (
        optional(v, "datadog_destination")?,
        optional(v, "otlp_destination")?,
    ) {
        (Some(d), None) => {
            let url = d.required("endpoint")?;
            url.with_text(|x| urls::destination(x, true))??;
            if let Some(secret) = optional(d, "api_key")? {
                secret.with_text(key)??;
            }
            if let Some(target) = approved {
                let ExportTarget::Datadog(expected, _) = target else {
                    return Err(ContractError::Scope);
                };
                equal(url, expected)?;
            }
            Ok(())
        }
        (None, Some(d)) => {
            let url = d.required("endpoint")?;
            url.with_text(|x| urls::destination(x, false))??;
            let headers = if let Some(target) = approved {
                let ExportTarget::Otlp(expected, names, _) = target else {
                    return Err(ContractError::Scope);
                };
                equal(url, expected)?;
                Some(names)
            } else {
                None
            };
            returned_headers(d.get("headers")?, headers)
        }
        _ => Err(ContractError::Combination),
    }
}
