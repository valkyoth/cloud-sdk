use super::{Action, Error, Label, Writer, atom, input, label, labels};

/// Rule API family. The legacy alias has configuration operations only.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Ruler {
    /// Mimir.
    Metrics,
    /// Loki.
    Logs,
    /// Loki's /api/prom compatibility family.
    LegacyLogs,
}

/// Read, replace or delete one explicitly selected part of a ruler.
#[derive(Clone, Copy)]
pub enum Rules<'a> {
    /// Active evaluation groups.
    Active,
    /// Active alert state.
    Alerts,
    /// Export every configured namespace.
    Groups,
    /// Export one namespace.
    Namespace(&'a str),
    /// Export one group.
    Group {
        /// Exact, unreserved namespace segment.
        namespace: &'a str,
        /// Named group within the selected namespace.
        group: &'a str,
    },
    /// Set one complete group. Replaces its previous contents.
    SetGroup {
        /// Exact, unreserved namespace segment.
        namespace: &'a str,
        /// Named group within the selected namespace.
        group: RuleGroup<'a>,
    },
    /// Delete one named group.
    DeleteGroup {
        /// Exact, unreserved namespace segment.
        namespace: &'a str,
        /// Named group within the selected namespace.
        group: &'a str,
    },
    /// Delete every group in the selected namespace.
    DeleteNamespace(&'a str),
}

impl Rules<'_> {
    pub(in crate::cockpit) fn action(self, ruler: Ruler) -> Result<Action, Error> {
        Ok(match (self, ruler) {
            (Self::Active, Ruler::Metrics) => Action::MetricRules,
            (Self::Active, Ruler::Logs) => Action::LogRules,
            (Self::Active, Ruler::LegacyLogs) => return Err(Error::Unsupported),
            (Self::Alerts, Ruler::Metrics) => Action::MetricAlerts,
            (Self::Alerts, Ruler::Logs) => Action::LogAlerts,
            (Self::Alerts, Ruler::LegacyLogs) => return Err(Error::Unsupported),
            (Self::Groups, Ruler::Metrics) => Action::MetricGroups,
            (Self::Groups, Ruler::Logs) => Action::LogGroups,
            (Self::Groups, Ruler::LegacyLogs) => Action::LegacyGroups,
            (Self::Namespace(_), Ruler::Metrics) => Action::MetricNamespace,
            (Self::Namespace(_), Ruler::Logs) => Action::LogNamespace,
            (Self::Namespace(_), Ruler::LegacyLogs) => Action::LegacyNamespace,
            (Self::Group { .. }, Ruler::Metrics) => Action::MetricGroup,
            (Self::Group { .. }, Ruler::Logs) => Action::LogGroup,
            (Self::Group { .. }, Ruler::LegacyLogs) => Action::LegacyGroup,
            (Self::SetGroup { .. }, Ruler::Metrics) => Action::MetricSetGroup,
            (Self::SetGroup { .. }, Ruler::Logs) => Action::LogSetGroup,
            (Self::SetGroup { .. }, Ruler::LegacyLogs) => Action::LegacySetGroup,
            (Self::DeleteGroup { .. }, Ruler::Metrics) => Action::MetricDeleteGroup,
            (Self::DeleteGroup { .. }, Ruler::Logs) => Action::LogDeleteGroup,
            (Self::DeleteGroup { .. }, Ruler::LegacyLogs) => Action::LegacyDeleteGroup,
            (Self::DeleteNamespace(_), Ruler::Metrics) => Action::MetricDeleteNamespace,
            (Self::DeleteNamespace(_), Ruler::Logs) => Action::LogDeleteNamespace,
            (Self::DeleteNamespace(_), Ruler::LegacyLogs) => Action::LegacyDeleteNamespace,
        })
    }
}

/// A complete named group of at most twenty rules.
#[derive(Clone, Copy)]
pub struct RuleGroup<'a> {
    /// Name unique within the namespace.
    pub name: &'a str,
    /// At least fifteen seconds.
    pub interval_seconds: u32,
    /// One to twenty entries.
    pub rules: &'a [Rule<'a>],
}

/// Outcome of evaluating the expression.
#[derive(Clone, Copy)]
pub enum Class {
    /// Record the result as a named series.
    Record,
    /// Fire an alert after sustained truth.
    Alert {
        /// Required firing duration in seconds.
        for_seconds: u32,
    },
}

/// A single typed recording rule or alert.
#[derive(Clone, Copy)]
pub struct Rule<'a> {
    /// Recording series or alert name.
    pub name: &'a str,
    /// Reviewed PromQL or LogQL expression.
    pub expression: &'a str,
    /// Rule type.
    pub class: Class,
    /// Labels to attach.
    pub labels: &'a [Label<'a>],
    /// Alert annotations. Not valid on a recording rule.
    pub annotations: &'a [Label<'a>],
}

// Restrict every range selector to a simple integer s/m/h duration.
// Refuse subqueries and time modifiers, not a local PromQL/LogQL evaluator.
fn check_expression(value: &str) -> Result<(), Error> {
    input(value, 4096)?;
    if value.contains('@')
        || value
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|v| v.eq_ignore_ascii_case("offset"))
    {
        return Err(Error::Unsupported);
    }
    let mut parts = value.split('[');
    if parts.next().is_some_and(|v| v.contains(']')) {
        return Err(Error::Invalid);
    }
    for part in parts {
        let (duration, tail) = part.split_once(']').ok_or(Error::Invalid)?;
        if tail.contains(']') {
            return Err(Error::Invalid);
        }
        let (number, max) = if let Some(s) = duration.strip_suffix('s') {
            (s, 3600)
        } else if let Some(s) = duration.strip_suffix('m') {
            (s, 60)
        } else if let Some(s) = duration.strip_suffix('h') {
            (s, 1)
        } else {
            return Err(Error::Unsupported);
        };
        if !number.bytes().all(|b| b.is_ascii_digit())
            || !number.parse::<u32>().is_ok_and(|n| (1..=max).contains(&n))
        {
            return Err(Error::Limit);
        }
    }
    Ok(())
}

impl RuleGroup<'_> {
    pub(in crate::cockpit) fn encode(
        self,
        ruler: Ruler,
        out: &mut Writer<'_>,
    ) -> Result<(), Error> {
        atom(self.name)?;
        if !(15..=86_400).contains(&self.interval_seconds) || !(1..=20).contains(&self.rules.len())
        {
            return Err(Error::Limit);
        }
        // JSON flow mappings are also YAML. Every string uses the SDK's
        // structured string encoder, never literal YAML fragments.
        out.string(r#"{"name":"#)?;
        out.json_string(self.name)?;
        out.string(r#","interval":""#)?;
        out.u64(u64::from(self.interval_seconds))?;
        out.string(r#"s","rules":["#)?;
        for (i, rule) in self.rules.iter().enumerate() {
            if i != 0 {
                out.byte(b',')?;
            }
            label(rule.name)?;
            check_expression(rule.expression)?;
            match rule.class {
                Class::Record => {
                    if !rule.annotations.is_empty() {
                        return Err(Error::Invalid);
                    }
                    out.string(r#"{"record":"#)?;
                    out.json_string(rule.name)?;
                }
                Class::Alert { for_seconds } => {
                    out.string(r#"{"alert":"#)?;
                    out.json_string(rule.name)?;
                    out.string(r#","for":""#)?;
                    out.u64(u64::from(for_seconds))?;
                    out.string(r#"s","annotations":"#)?;
                    labels(out, rule.annotations, 65)?;
                }
            }
            out.string(r#","expr":"#)?;
            out.json_string(rule.expression)?;
            out.string(r#","labels":"#)?;
            labels(
                out,
                rule.labels,
                if ruler == Ruler::Metrics { 65 } else { 15 },
            )?;
            out.byte(b'}')?;
        }
        out.string("]}")
    }
}
