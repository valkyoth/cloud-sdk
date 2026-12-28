use super::{
    Data, Error, Labels, Prepared, Reply, Request, Text, Value, Vec, count, map, metrics::labels,
    required, text,
};
use crate::{cockpit::Manager, identity::ResourceId, wire::scalar::Timestamp};

/// Active rule group, not a configuration for resubmission.
#[derive(Debug)]
pub struct EvaluationGroup {
    /// Group name.
    pub name: Text,
    /// Source file or namespace.
    pub file: Text,
    /// Evaluations in this group.
    pub rules: Vec<Evaluation>,
}

/// Current rule evaluation.
#[derive(Debug)]
pub struct Evaluation {
    /// Rule identifier.
    pub name: Text,
    /// Server-reported query.
    pub query: Text,
    /// Alerting or recording.
    pub kind: Text,
    /// Last evaluation health.
    pub health: Text,
}

/// One active ruler alert.
#[derive(Debug)]
pub struct ActiveAlert {
    /// Alert labels.
    pub labels: Labels,
    /// Alert annotations.
    pub annotations: Labels,
    /// Firing or pending.
    pub state: Text,
    /// Last observed value.
    pub value: Text,
}

pub(super) fn evaluation(p: &Prepared<'_>, data: &Value) -> Result<Data, Error> {
    let mut total = 0;
    match p.action.descriptor().reply {
        Reply::Rules => Ok(Data::Rules(map(
            data.required("groups")?,
            p.bounds.items.min(70),
            |v| {
                let rules = v.required("rules")?;
                count(&mut total, rules.array()?.len(), p.bounds.points)?;
                Ok(EvaluationGroup {
                    name: required(v, "name", 1024)?,
                    file: required(v, "file", 1024)?,
                    rules: map(rules, 20, |rule| {
                        Ok(Evaluation {
                            name: required(rule, "name", 1024)?,
                            query: required(rule, "query", 4096)?,
                            kind: choice(rule, "type", &["alerting", "recording"])?,
                            health: required(rule, "health", 64)?,
                        })
                    })?,
                })
            },
        )?)),
        Reply::Alerts => Ok(Data::Alerts(map(
            data.required("alerts")?,
            p.bounds.items,
            |v| {
                Ok(ActiveAlert {
                    labels: labels(v.required("labels")?, 65)?,
                    annotations: labels(v.required("annotations")?, 65)?,
                    state: choice(v, "state", &["firing", "pending"])?,
                    value: required(v, "value", 128)?,
                })
            },
        )?)),
        _ => Err(Error::Response),
    }
}

/// Operational view of Alertmanager. Includes no raw configuration or links.
#[derive(Debug)]
pub struct ManagerStatus {
    /// Ready, settling or disabled.
    pub cluster: Text,
    /// Reported version.
    pub version: Text,
    /// Up-since timestamp.
    pub uptime: Timestamp,
}

/// Checked matcher in a returned silence.
#[derive(Debug)]
pub struct ObservedMatcher {
    /// Label name.
    pub name: Text,
    /// Match text.
    pub value: Text,
    /// Regex indicator.
    pub regex: bool,
    /// Match polarity.
    pub equal: bool,
}

/// Observed silence, never implicitly reapplied or used as an endpoint.
#[derive(Debug)]
pub struct ObservedSilence {
    /// Concrete silence UUID.
    pub id: Text,
    /// Current server state.
    pub state: Text,
    /// UTC start.
    pub starts: Timestamp,
    /// UTC end.
    pub ends: Timestamp,
    /// Time of last change.
    pub updated: Timestamp,
    /// Original creator.
    pub author: Text,
    /// Explanation.
    pub comment: Text,
    /// Matched labels.
    pub matchers: Vec<ObservedMatcher>,
}

/// One checked Alertmanager alert, intentionally omitting generator URLs.
#[derive(Debug)]
pub struct Notification {
    /// Alert fingerprint, opaque.
    pub fingerprint: Text,
    /// Label identity.
    pub labels: Labels,
    /// Annotations.
    pub annotations: Labels,
    /// Alert state.
    pub state: Text,
    /// Assigned receivers.
    pub receivers: Vec<Text>,
    /// Alert start.
    pub starts: Timestamp,
    /// Alert expiry.
    pub ends: Timestamp,
    /// Most recent update.
    pub updated: Timestamp,
}

/// One group of Alertmanager notifications.
#[derive(Debug)]
pub struct NotificationGroup {
    /// Group labels.
    pub labels: Labels,
    /// Receiver name.
    pub receiver: Text,
    /// Notifications.
    pub alerts: Vec<Notification>,
}

fn timestamp(value: &Value, key: &str) -> Result<Timestamp, Error> {
    Ok(value.required(key)?.with_text(Timestamp::parse)??)
}

fn choice(value: &Value, key: &str, choices: &[&str]) -> Result<Text, Error> {
    let item = required(value, key, 64)?;
    if !item.with_text(|s| choices.contains(&s)) {
        return Err(Error::Response);
    }
    Ok(item)
}

fn silence_id(v: &Value, key: &str, expected: Option<ResourceId<'_>>) -> Result<Text, Error> {
    let id = required(v, key, 36)?;
    if !id.with_text(|s| ResourceId::new(s).is_ok() && expected.is_none_or(|e| e.as_str() == s)) {
        return Err(Error::Response);
    }
    Ok(id)
}

fn silence(v: &Value, expected: Option<ResourceId<'_>>) -> Result<ObservedSilence, Error> {
    let matchers = map(v.required("matchers")?, 32, |m| {
        Ok(ObservedMatcher {
            name: required(m, "name", 1024)?,
            value: text(m.required("value")?, 2048)?,
            regex: m.required("isRegex")?.boolean()?,
            equal: m
                .get("isEqual")?
                .map(Value::boolean)
                .transpose()?
                .unwrap_or(true),
        })
    })?;
    if matchers.is_empty() {
        return Err(Error::Response);
    }
    Ok(ObservedSilence {
        id: silence_id(v, "id", expected)?,
        state: choice(
            v.required("status")?,
            "state",
            &["active", "expired", "pending"],
        )?,
        starts: timestamp(v, "startsAt")?,
        ends: timestamp(v, "endsAt")?,
        updated: timestamp(v, "updatedAt")?,
        author: text(v.required("createdBy")?, 256)?,
        comment: text(v.required("comment")?, 4096)?,
        matchers,
    })
}

fn receiver(v: &Value) -> Result<Text, Error> {
    required(v, "name", 1024)
}

fn alert(v: &Value) -> Result<Notification, Error> {
    let status = v.required("status")?;
    for key in ["silencedBy", "inhibitedBy", "mutedBy"] {
        let ids = status.required(key)?.array()?;
        if ids.len() > 1000 {
            return Err(Error::Limit);
        }
        for item in ids {
            if !item.with_text(|s| s.len() <= 1024)? {
                return Err(Error::Limit);
            }
        }
    }
    Ok(Notification {
        fingerprint: required(v, "fingerprint", 256)?,
        labels: labels(v.required("labels")?, 65)?,
        annotations: labels(v.required("annotations")?, 65)?,
        state: choice(status, "state", &["unprocessed", "active", "suppressed"])?,
        receivers: map(v.required("receivers")?, 128, receiver)?,
        starts: timestamp(v, "startsAt")?,
        ends: timestamp(v, "endsAt")?,
        updated: timestamp(v, "updatedAt")?,
    })
}

pub(super) fn decode(p: &Prepared<'_>, root: &Value) -> Result<Data, Error> {
    let Request::Manager(manager) = p.request else {
        return Err(Error::Response);
    };
    let max = p.bounds.items;
    let mut total = 0;
    Ok(match manager {
        Manager::Status => {
            root.required("config")?
                .required("original")?
                .with_text(|_| ())?;
            let version = root.required("versionInfo")?;
            for key in ["revision", "branch", "buildUser", "buildDate", "goVersion"] {
                version.required(key)?.with_text(|_| ())?;
            }
            Data::Status(ManagerStatus {
                version: required(version, "version", 256)?,
                cluster: choice(
                    root.required("cluster")?,
                    "status",
                    &["ready", "settling", "disabled"],
                )?,
                uptime: timestamp(root, "uptime")?,
            })
        }
        Manager::Receivers => Data::Receivers(map(root, max, receiver)?),
        Manager::Silences => Data::Silences(map(root, max, |s| silence(s, None))?),
        Manager::Silence(id) => Data::Silence(silence(root, Some(id))?),
        Manager::SetSilence(s) => Data::SilenceId(silence_id(root, "silenceID", s.id)?),
        Manager::Alerts => Data::Notifications(map(root, max, alert)?),
        Manager::Groups => Data::Groups(map(root, max, |v| {
            let items = v.required("alerts")?;
            count(&mut total, items.array()?.len(), p.bounds.points)?;
            Ok(NotificationGroup {
                labels: labels(v.required("labels")?, 65)?,
                receiver: receiver(v.required("receiver")?)?,
                alerts: map(items, max, alert)?,
            })
        })?),
        _ => return Err(Error::Response),
    })
}
