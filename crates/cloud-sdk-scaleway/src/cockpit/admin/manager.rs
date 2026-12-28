use super::{Action, Error, Label, Writer, atom, input, label, labels};
use crate::{identity::ResourceId, wire::scalar::Timestamp};

/// The documented Alertmanager v2 routes under /alertmanager and
/// Mimir's separate tenant configuration API at /api/v1/alerts.
#[derive(Clone, Copy)]
pub enum Manager<'a> {
    /// Build information, under the Alertmanager prefix.
    Build,
    /// Cluster health and version.
    Status,
    /// List notification receivers.
    Receivers,
    /// List current silences.
    Silences,
    /// Fetch one silence.
    Silence(ResourceId<'a>),
    /// Create or replace a silence.
    SetSilence(Silence<'a>),
    /// Expire a silence.
    ExpireSilence(ResourceId<'a>),
    /// Current alerts.
    Alerts,
    /// Submit an explicit notification batch.
    Send(&'a [Alert<'a>]),
    /// Alerts grouped by receiver.
    Groups,
    /// Export the tenant configuration.
    Config,
    /// Replace the tenant configuration.
    SetConfig(AlertConfig<'a>),
    /// Remove the tenant configuration.
    DeleteConfig,
}

impl Manager<'_> {
    pub(in crate::cockpit) fn action(self) -> Action {
        match self {
            Self::Build => Action::ManagerBuild,
            Self::Status => Action::ManagerStatus,
            Self::Receivers => Action::ManagerReceivers,
            Self::Silences => Action::ManagerSilences,
            Self::Silence(_) => Action::ManagerSilence,
            Self::SetSilence(_) => Action::ManagerSetSilence,
            Self::ExpireSilence(_) => Action::ManagerExpireSilence,
            Self::Alerts => Action::ManagerAlerts,
            Self::Send(_) => Action::ManagerSend,
            Self::Groups => Action::ManagerGroups,
            Self::Config => Action::ManagerConfig,
            Self::SetConfig(_) => Action::ManagerSetConfig,
            Self::DeleteConfig => Action::ManagerDeleteConfig,
        }
    }

    pub(in crate::cockpit) fn encode(self, out: &mut Writer<'_>) -> Result<(), Error> {
        match self {
            Self::SetConfig(config) => config.encode(out),
            Self::SetSilence(silence) => silence.encode(out),
            Self::Send(alerts) => {
                if !(1..=100).contains(&alerts.len()) {
                    return Err(Error::Limit);
                }
                out.byte(b'[')?;
                for (i, alert) in alerts.iter().enumerate() {
                    if i != 0 {
                        out.byte(b',')?;
                    }
                    alert.encode(out)?;
                }
                out.byte(b']')
            }
            _ => Err(Error::Unsupported),
        }
    }
}

/// A typed matcher, including the polarity and regex flags from the v2 API.
#[derive(Clone, Copy)]
pub struct Matcher<'a> {
    /// Label key.
    pub name: &'a str,
    /// Exact match or server-side expression.
    pub value: &'a str,
    /// Whether the service should treat value as a regular expression.
    pub regex: bool,
    /// Positive or negative matcher.
    pub equal: bool,
}

/// Explicit finite silence. At least one exact positive matcher must
/// narrow the affected set. Remote matching semantics are not evaluated.
#[derive(Clone, Copy)]
pub struct Silence<'a> {
    /// Absent for create, concrete silence ID for replacement.
    pub id: Option<ResourceId<'a>>,
    /// Required, bounded matcher list.
    pub matchers: &'a [Matcher<'a>],
    /// UTC start.
    pub starts: Timestamp,
    /// UTC end, strictly later and at most thirty days from start.
    pub ends: Timestamp,
    /// Operator identifier.
    pub author: &'a str,
    /// Reason for suppressing notifications.
    pub comment: &'a str,
}

fn interval(out: &mut Writer<'_>, starts: Timestamp, ends: Timestamp) -> Result<(), Error> {
    let span = ends
        .seconds()
        .checked_sub(starts.seconds())
        .ok_or(Error::Limit)?;
    if ends <= starts || span > 2_592_000 || span == 2_592_000 && ends.nanos() > starts.nanos() {
        return Err(Error::Invalid);
    }
    out.string(r#""startsAt":"#)?;
    out.json_string(starts.encode()?.as_str())?;
    out.string(r#","endsAt":"#)?;
    out.json_string(ends.encode()?.as_str())
}

impl Silence<'_> {
    fn encode(self, out: &mut Writer<'_>) -> Result<(), Error> {
        if !(1..=32).contains(&self.matchers.len())
            || !self
                .matchers
                .iter()
                .any(|m| m.equal && !m.regex && !m.value.is_empty())
        {
            return Err(Error::Invalid);
        }
        input(self.author, 256)?;
        input(self.comment, 1024)?;
        out.byte(b'{')?;
        interval(out, self.starts, self.ends)?;
        if let Some(id) = self.id {
            out.string(r#","id":"#)?;
            out.json_string(id.as_str())?;
        }
        out.string(r#","createdBy":"#)?;
        out.json_string(self.author)?;
        out.string(r#","comment":"#)?;
        out.json_string(self.comment)?;
        out.string(r#","matchers":["#)?;
        for (i, m) in self.matchers.iter().enumerate() {
            if i != 0 {
                out.byte(b',')?;
            }
            label(m.name)?;
            input(m.value, 2048)?;
            out.string(r#"{"name":"#)?;
            out.json_string(m.name)?;
            out.string(r#","value":"#)?;
            out.json_string(m.value)?;
            out.string(r#","isRegex":"#)?;
            out.string(if m.regex { "true" } else { "false" })?;
            out.string(r#","isEqual":"#)?;
            out.string(if m.equal { "true" } else { "false" })?;
            out.byte(b'}')?;
        }
        out.string("]}")
    }
}

/// Caller-supplied alert. Untrusted generator links are never copied.
#[derive(Clone, Copy)]
pub struct Alert<'a> {
    /// Include a nonempty alertname.
    pub labels: &'a [Label<'a>],
    /// Additional context.
    pub annotations: &'a [Label<'a>],
    /// Start of the alert.
    pub starts: Timestamp,
    /// Explicit expiry.
    pub ends: Timestamp,
}

impl Alert<'_> {
    fn encode(self, out: &mut Writer<'_>) -> Result<(), Error> {
        if !self
            .labels
            .iter()
            .any(|v| v.name == "alertname" && !v.value.trim().is_empty())
        {
            return Err(Error::Invalid);
        }
        out.byte(b'{')?;
        interval(out, self.starts, self.ends)?;
        out.string(r#","labels":"#)?;
        labels(out, self.labels, 65)?;
        out.string(r#","annotations":"#)?;
        labels(out, self.annotations, 65)?;
        out.byte(b'}')
    }
}

/// Strict single-receiver replacement. The caller must independently verify
/// and authorize the receiver. The SDK never resolves or calls this host.
#[derive(Clone, Copy)]
pub struct AlertConfig<'a> {
    /// Logical receiver name, not a template expression.
    pub receiver: &'a str,
    /// Approved public DNS name (no scheme, port, userinfo, path or IP).
    pub webhook_host: &'a str,
    /// A single unreserved path segment on the receiver.
    pub webhook_path: &'a str,
}

impl AlertConfig<'_> {
    fn encode(self, out: &mut Writer<'_>) -> Result<(), Error> {
        atom(self.receiver)?;
        atom(self.webhook_path)?;
        let host = self.webhook_host;
        let (_, tld) = host.rsplit_once('.').ok_or(Error::Invalid)?;
        if host.len() > 253
            || tld.len() < 2
            || !tld.bytes().all(|b| b.is_ascii_lowercase())
            || matches!(tld, "local" | "localhost" | "internal" | "arpa")
            || host.split('.').any(|part| {
                part.is_empty()
                    || part.len() > 63
                    || part.starts_with('-')
                    || part.ends_with('-')
                    || !part
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
        {
            return Err(Error::Invalid);
        }
        // Mimir embeds the Alertmanager document as a string. Only the
        // validated unreserved names above enter this fixed inner document.
        out.string(r#"{"template_files":{},"alertmanager_config":""#)?;
        out.json_string_escaped("route:\n  receiver: '")?;
        out.json_string_escaped(self.receiver)?;
        out.json_string_escaped("'\nreceivers:\n  - name: '")?;
        out.json_string_escaped(self.receiver)?;
        out.json_string_escaped("'\n    webhook_configs:\n      - url: 'https://")?;
        out.json_string_escaped(host)?;
        out.byte(b'/')?;
        out.json_string_escaped(self.webhook_path)?;
        out.json_string_escaped("'\n")?;
        out.string(r#""}"#)
    }
}
