//! Exact response families. A result page is not evidence of completion.
use super::*;

const RESULT_PAGE: usize = 512 * 1024;

fn guarded(value: &Value, kind: &str) -> Result<()> {
    match value.kind() {
        Json::Array => {
            for item in value.array()? {
                guarded(item, kind)?
            }
            Ok(())
        }
        Json::Object => output::visit(value, |key, child| field(kind, key, child)),
        _ => Ok(()),
    }
}

fn field(kind: &str, key: &str, child: &Value) -> Result<()> {
    // These payloads must not leak into unrelated response shapes
    // (including public catalog rows or unrecognized extensions).
    let allowed = matches!(
        (kind, key),
        ("applications", "input_template")
            | ("platforms", "documentation_url")
            | ("jobs" | "sessions", "parameters")
            | ("jobs", "result_distribution")
            | ("processes", "input")
            | ("job_results" | "process_results", "result")
            | ("job_results" | "models", "url")
            | ("circuit", "perceval_circuit" | "qiskit_circuit")
    );
    if !allowed
        && [
            "input_template",
            "documentation_url",
            "parameters",
            "result_distribution",
            "input",
            "result",
            "url",
            "perceval_circuit",
            "qiskit_circuit",
            "circuit",
            "payload",
            "password",
            "secret_key",
            "private_key",
            "access_token",
            "token",
        ]
        .iter()
        .any(|name| key.eq_ignore_ascii_case(name))
    {
        return Err(ContractError::Value);
    }
    guarded(child, "")
}

fn model(s: Subject<'_>, v: &Value) -> Result<()> {
    identifier(s, v, "models", "model_id")?;
    ownership(s, v)?;
    if let Some(link) = present(v, "url")? {
        checked(link, url)?
    }
    Ok(())
}

// Some responses omit their resource and parent entirely. Do not ignore a
// contradictory identifier if a provider extension supplies it.
fn related(s: Subject<'_>, v: &Value) -> Result<()> {
    let check = |key: &str, id: ResourceId<'_>| -> Result<()> {
        if let Some(value) = v.get(key)? {
            equal(value, id.as_str())?;
        }
        Ok(())
    };
    match review::current(s)?.evidence {
        QaasEvidence::Job { id, session } => {
            check("job_id", id)?;
            check("session_id", session)
        }
        QaasEvidence::Session { id, platform } => {
            check("session_id", id)?;
            check("platform_id", platform)
        }
        QaasEvidence::Process {
            id,
            platform,
            application,
        } => {
            check("process_id", id)?;
            check("platform_id", platform)?;
            check("application_id", application)
        }
        _ => Err(ContractError::Intent),
    }
}

fn circuit(s: Subject<'_>, value: &Value) -> Result<()> {
    related(s, value)?;
    let [first, second] = CONTENT;
    match (present(value, first)?, present(value, second)?) {
        (Some(text), None) | (None, Some(text)) => text.with_text(|v| opaque(v, PAYLOAD))?,
        _ => Err(ContractError::Combination),
    }
}

fn result(s: Subject<'_>, item: &Value, key: &str, total: &mut usize) -> Result<()> {
    related(s, item)?;
    let parent = item.required(key)?;
    echo(parent, s.path(key).ok_or(ContractError::Scope)?)?;
    let inline = present(item, "result")?;
    let link = present(item, "url")?;
    if let Some(data) = inline {
        let len = data.with_text(str::len)?;
        if len == 0 {
            return Err(ContractError::Missing);
        }
        bound(len, PAYLOAD)?;
        *total = total.checked_add(len).ok_or(ContractError::Limit)?;
    }
    if let Some(value) = link {
        checked(value, url)?;
        *total = total
            .checked_add(value.with_text(str::len)?)
            .ok_or(ContractError::Limit)?;
    } else if inline.is_none() {
        return Err(ContractError::Missing);
    }
    bound(*total, RESULT_PAGE)
}

fn item(s: Subject<'_>, op: &str, kind: &str, v: &Value) -> Result<()> {
    guarded(v, kind)?;
    check_account(s.account(), v)?;
    match kind {
        "applications" => catalog::application(s, v),
        "platforms" => catalog::platform(s, v),
        "bookings" => lifecycle::booking(s, op, v),
        "jobs" => lifecycle::job(s, op, v),
        "models" => model(s, v),
        "sessions" => lifecycle::session(s, op, v),
        "processes" => lifecycle::process(s, op, v),
        "circuit" => circuit(s, v),
        _ => Err(ContractError::Route),
    }
}

fn page(s: Subject<'_>, op: &str, name: &str, v: &Value) -> Result<()> {
    if matches!(name, "acls" | "job_results" | "process_results") {
        related(s, v)?;
    }
    output::visit(v, |field, node| {
        if field == name || field == "total_count" {
            return Ok(());
        }
        // No other response-level payload is declared on these pages.
        self::field("", field, node)
    })?;
    let values = v.required(name)?.array()?;
    bound(values.len(), 100)?;
    let mut total = 0usize;
    for (i, entry) in values.iter().enumerate() {
        match name {
            "acls" => {
                checked(entry, label)?;
                unique(previous(values, i)?, entry, None)?;
            }
            "job_results" | "process_results" => {
                guarded(entry, name)?;
                check_account(s.account(), entry)?;
                result(
                    s,
                    entry,
                    if name == "job_results" {
                        "job_id"
                    } else {
                        "process_id"
                    },
                    &mut total,
                )?;
            }
            _ => {
                item(s, op, name, entry)?;
                unique(previous(values, i)?, entry.required("id")?, Some("id"))?;
            }
        }
    }
    Ok(())
}

pub(super) fn check(s: Subject<'_>, spec: &Spec, op: &str, v: &Value) -> Result<()> {
    if let Some(paging) = spec.pages {
        return page(s, op, paging.name, v);
    }
    let kind = match op {
        "GetApplication" => "applications",
        "GetPlatform" => "platforms",
        "GetBooking" | "UpdateBooking" => "bookings",
        "GetJob" | "CreateJob" | "CancelJob" | "UpdateJob" => "jobs",
        "GetJobCircuit" => "circuit",
        "GetModel" | "CreateModel" => "models",
        "GetProcess" | "CreateProcess" | "CancelProcess" | "UpdateProcess" => "processes",
        "GetSession" | "CreateSession" | "TerminateSession" | "UpdateSession" => "sessions",
        // DELETE success is an empty 204, never a JSON response.
        _ => return Err(ContractError::Route),
    };
    item(s, op, kind, v)
}
