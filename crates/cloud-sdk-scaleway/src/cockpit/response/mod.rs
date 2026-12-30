//! Closed response projections. Unknown upstream metadata is never executed,
//! followed or promoted to an authority. JSON decoding uses the C11 limits.
use super::{Action, Bounds, Error, Prepared, Request, Text, catalog::Reply};
use crate::{
    endpoint::CockpitKind,
    wire::{
        CodecError,
        json::{self, Kind, Value},
    },
};
use alloc::vec::Vec;
use cloud_sdk::transport::{ContentType, MediaType};

mod admin;
mod export;
mod metrics;
mod telemetry;
mod trace;
pub use admin::*;
pub use export::*;
pub use metrics::*;
pub use telemetry::*;
pub use trace::*;

/// Typed response and nonfatal query warnings. Warnings can signal an
/// incomplete result and should be inspected before acting on the values.
#[derive(Debug)]
pub struct Response {
    /// Matched action and method.
    pub action: Action,
    /// Operation-specific payload.
    pub data: Data,
    /// Prometheus warnings and infos, kept out of diagnostics.
    pub notices: Vec<Text>,
}

/// Only admitted response shapes. No generic JSON or reusable submission body.
#[derive(Debug)]
#[non_exhaustive]
pub enum Data {
    /// Evaluated metric data, including LogQL metric queries.
    Samples(Samples),
    /// Matching log streams.
    Streams(Vec<Stream>),
    /// Exemplar observations by series.
    Exemplars(Vec<ExemplarSeries>),
    /// Distinct label sets.
    Series(Vec<Labels>),
    /// Label names or values; also flat trace tag names and values.
    Names(Vec<Text>),
    /// Metric descriptions, by name.
    Metadata(Vec<Metadata>),
    /// Reported build version.
    Build(Text),
    /// Text exposition samples, not remote-read protobuf.
    Federation(Vec<ExposedSample>),
    /// Active rule evaluations.
    Rules(Vec<EvaluationGroup>),
    /// Active ruler alerts.
    Alerts(Vec<ActiveAlert>),
    /// Inert, bounded rule configuration export.
    RulesExport(Configuration),
    /// Inert, bounded Alertmanager configuration export.
    ManagerExport(Configuration),
    /// Checked Tempo echo.
    Echo,
    /// Trace spans checked against the requested trace ID.
    Spans(Vec<TraceSpan>),
    /// Trace search results.
    Traces(Vec<TraceHit>),
    /// Scope-grouped tag names.
    Scopes(Vec<ScopeTags>),
    /// Typed trace tag values.
    Tags(Vec<TagValue>),
    /// Alertmanager readiness and version.
    Status(ManagerStatus),
    /// Receiver names.
    Receivers(Vec<Text>),
    /// Registered silences.
    Silences(Vec<ObservedSilence>),
    /// Current requested silence.
    Silence(ObservedSilence),
    /// Confirmed silence identifier.
    SilenceId(Text),
    /// Alertmanager notifications.
    Notifications(Vec<Notification>),
    /// Notifications grouped by receiver.
    Groups(Vec<NotificationGroup>),
    /// Server accepted a mutation. Does not imply a remote postcondition.
    Accepted,
}

pub(super) fn media(reply: Reply) -> &'static [MediaType<'static>] {
    match reply {
        Reply::RuleExport | Reply::ConfigExport => {
            &[MediaType::APPLICATION_YAML, MediaType::TEXT_YAML]
        }
        Reply::Exposition | Reply::Echo => &[MediaType::TEXT_PLAIN],
        Reply::Accepted => &[MediaType::JSON, MediaType::TEXT_PLAIN],
        _ => &[MediaType::JSON],
    }
}

pub(super) fn decode(
    p: &Prepared<'_>,
    status: u16,
    content_type: Option<&str>,
    body: &[u8],
) -> Result<Response, Error> {
    let descriptor = p.action.descriptor();
    let reply = descriptor.reply;
    if body.len() > p.bounds.response_bytes {
        return Err(Error::Limit);
    }
    if status != descriptor.status {
        return Err(if status == 429 {
            Error::Throttled
        } else {
            Error::Status(status)
        });
    }
    let content = content_type
        .map(ContentType::new)
        .transpose()
        .map_err(|_| Error::Media)?;
    if let Some(content) = content {
        if !media(reply).iter().any(|m| content.matches(*m)) {
            return Err(Error::Media);
        }
    } else if reply != Reply::Accepted || !body.is_empty() {
        return Err(Error::Media);
    }
    let mut notices = Vec::new();
    let data = match reply {
        Reply::Accepted if body.is_empty() => Data::Accepted,
        Reply::Accepted => return Err(Error::Response),
        Reply::Queued => {
            if body.is_empty() || body.len() > 4096 {
                return Err(Error::Response);
            }
            let root = json::decode(body, p.bounds.response_bytes)?;
            success(&root)?;
            Data::Accepted
        }
        Reply::RuleExport | Reply::ConfigExport | Reply::Exposition | Reply::Echo => {
            export::decode(p, core::str::from_utf8(body).map_err(|_| Error::Response)?)?
        }
        _ => {
            let root = json::decode(body, p.bounds.response_bytes)?;
            match descriptor.kind {
                CockpitKind::Metrics | CockpitKind::Logs => {
                    success(&root)?;
                    for name in ["warnings", "infos"] {
                        if let Some(values) = root.get(name)? {
                            for value in values.array()? {
                                push(&mut notices, text(value, 4096)?, 64)?;
                            }
                        }
                    }
                    metrics::decode(p, root.required("data")?)?
                }
                CockpitKind::Traces => trace::decode(p, &root)?,
                CockpitKind::AlertManager if reply == Reply::Build => {
                    success(&root)?;
                    metrics::decode(p, root.required("data")?)?
                }
                CockpitKind::AlertManager => admin::decode(p, &root)?,
            }
        }
    };
    Ok(Response {
        action: p.action,
        data,
        notices,
    })
}

fn success(root: &Value) -> Result<(), Error> {
    let mut ok = root.required("status")?.with_text(|s| s == "success")?;
    for key in ["error", "errorType"] {
        if let Some(value) = root.get(key)? {
            ok &= value.kind() == Kind::Null || value.with_text(str::is_empty)?;
        }
    }
    if ok { Ok(()) } else { Err(Error::Query) }
}

fn text(v: &Value, max: usize) -> Result<Text, Error> {
    v.with_text(|s| Text::new(s, max))?
}

fn required(v: &Value, key: &str, max: usize) -> Result<Text, Error> {
    let result = text(v.required(key)?, max)?;
    if result.with_text(str::is_empty) {
        return Err(Error::Response);
    }
    Ok(result)
}

fn optional(v: &Value, key: &str, max: usize) -> Result<Option<Text>, Error> {
    v.get(key)?.map(|s| text(s, max)).transpose()
}

fn push<T>(out: &mut Vec<T>, value: T, max: usize) -> Result<(), Error> {
    if out.len() >= max {
        return Err(Error::Limit);
    }
    out.try_reserve(1).map_err(|_| Error::Allocation)?;
    out.push(value);
    Ok(())
}

fn map<T>(
    v: &Value,
    max: usize,
    mut f: impl FnMut(&Value) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
    let input = v.array()?;
    if input.len() > max {
        return Err(Error::Limit);
    }
    let mut result = Vec::new();
    result
        .try_reserve_exact(input.len())
        .map_err(|_| Error::Allocation)?;
    for item in input {
        result.push(f(item)?);
    }
    Ok(result)
}

fn fields<T>(
    v: &Value,
    max: usize,
    mut f: impl FnMut(&str, &Value) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
    let mut items = Vec::new();
    let mut error = None;
    v.visit_fields(|name, value| {
        if let Err(cause) = f(name, value).and_then(|item| push(&mut items, item, max)) {
            error = Some(cause);
            return Err(CodecError::InvalidJson);
        }
        Ok(())
    })
    .map_err(|e| error.unwrap_or_else(|| e.into()))?;
    Ok(items)
}

fn count(value: &mut usize, amount: usize, max: usize) -> Result<(), Error> {
    *value = value
        .checked_add(amount)
        .filter(|n| *n <= max)
        .ok_or(Error::Limit)?;
    Ok(())
}
