use super::{Data, Error, Labels, Prepared, Reply, Request, Text, Vec, metrics::numeric, push};
use crate::cockpit::{Rules, types::label};

/// A protected YAML export, never parsed as configuration, applied to a
/// receiver or accepted as a request. Validate independently before use.
#[derive(Debug)]
pub struct Configuration(Text);

impl Configuration {
    /// Borrow the untrusted UTF-8 document for inspection or archival.
    /// This does not attest its YAML syntax, semantics or origin.
    pub fn with_export<T>(&self, inspect: impl FnOnce(&str) -> T) -> T {
        self.0.with_text(inspect)
    }
}

/// One Prometheus text-format federation sample.
#[derive(Debug)]
pub struct ExposedSample {
    /// Metric family or sample name.
    pub name: Text,
    /// Sample labels.
    pub labels: Labels,
    /// Exact numeric spelling.
    pub value: Text,
    /// Optional timestamp in Unix milliseconds.
    pub timestamp_ms: Option<i64>,
}

fn quoted(input: &str) -> Result<(Text, &str), Error> {
    const MAX_LABEL_BYTES: usize = 2048;
    let source = input.strip_prefix('"').ok_or(Error::Response)?;
    // Escapes only shrink the encoded text.
    let mut value = Text::with_capacity(source.len().min(MAX_LABEL_BYTES))?;
    let mut chars = source.char_indices();
    while let Some((pos, c)) = chars.next() {
        let c = match c {
            '"' => {
                let next = pos.checked_add(1).ok_or(Error::Limit)?;
                return Ok((value, source.get(next..).ok_or(Error::Response)?));
            }
            '\\' => match chars.next() {
                Some((_, c @ ('\\' | '"'))) => c,
                Some((_, 'n')) => '\n',
                _ => return Err(Error::Response),
            },
            c if c.is_control() => return Err(Error::Response),
            c => c,
        };
        value.append(c, MAX_LABEL_BYTES)?;
    }
    Err(Error::Response)
}

fn label_set(mut rest: &str) -> Result<(Labels, &str), Error> {
    let mut output: Labels = Vec::new();
    if let Some(after) = rest.strip_prefix('{') {
        rest = after;
        loop {
            if let Some(after) = rest.strip_prefix('}') {
                rest = after;
                break;
            }
            let (key, tail) = rest.split_once('=').ok_or(Error::Response)?;
            label(key).map_err(|_| Error::Response)?;
            if output.iter().any(|(name, _)| name.with_text(|s| s == key)) {
                return Err(Error::Response);
            }
            let (value, after) = quoted(tail)?;
            push(&mut output, (Text::new(key, 1024)?, value), 65)?;
            rest = match after.strip_prefix(',') {
                Some(next) => next,
                None if after.starts_with('}') => after,
                _ => return Err(Error::Response),
            };
        }
    }
    Ok((output, rest))
}

fn sample(line: &str) -> Result<ExposedSample, Error> {
    let pos = line.find(['{', ' ', '\t']).ok_or(Error::Response)?;
    let (name, rest) = line.split_at_checked(pos).ok_or(Error::Response)?;
    if name.is_empty()
        || name.starts_with(|c: char| c.is_ascii_digit())
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b':'))
    {
        return Err(Error::Response);
    }
    let (labels, rest) = label_set(rest)?;
    if !rest.starts_with([' ', '\t']) {
        return Err(Error::Response);
    }
    let mut items = rest.split_ascii_whitespace();
    let value = items.next().filter(|v| numeric(v)).ok_or(Error::Response)?;
    let timestamp_ms = items
        .next()
        .map(|s| s.parse::<i64>().map_err(|_| Error::Response))
        .transpose()?;
    if items.next().is_some() {
        return Err(Error::Response);
    }
    Ok(ExposedSample {
        name: Text::new(name, 1024)?,
        labels,
        value: Text::new(value, 128)?,
        timestamp_ms,
    })
}

fn configuration(p: &Prepared<'_>, body: &str) -> Result<Configuration, Error> {
    let mut lines = body.lines().filter(|l| !l.trim().is_empty() && *l != "---");
    let first = lines.next().ok_or(Error::Response)?;
    if first.len() > 65_536 || body.contains('\0') {
        return Err(Error::Response);
    }
    // Envelope checks only. Do not expand YAML aliases, tags, templates,
    // receivers or external references in returned documents.
    match p.request {
        Request::Rules(_, Rules::Group { group, .. }) => {
            if first
                .strip_prefix("name:")
                .is_none_or(|s| s.trim() != group)
            {
                return Err(Error::Response);
            }
        }
        Request::Rules(_, Rules::Namespace(name)) => {
            if first != "name:"
                && first.strip_suffix(':') != Some(name)
                && !first.starts_with("name: ")
            {
                return Err(Error::Response);
            }
        }
        Request::Rules(_, Rules::Groups) => {
            if first != "{}" && !first.ends_with(':') {
                return Err(Error::Response);
            }
        }
        Request::Manager(_) => {
            if !body.lines().any(|l| l.starts_with("alertmanager_config:")) {
                return Err(Error::Response);
            }
        }
        _ => return Err(Error::Response),
    }
    if lines.any(|l| l.len() > 65_536) {
        return Err(Error::Limit);
    }
    Ok(Configuration(Text::new(body, p.bounds.response_bytes)?))
}

pub(super) fn decode(p: &Prepared<'_>, body: &str) -> Result<Data, Error> {
    match p.action.descriptor().reply {
        Reply::RuleExport => Ok(Data::RulesExport(configuration(p, body)?)),
        Reply::ConfigExport => Ok(Data::ManagerExport(configuration(p, body)?)),
        Reply::Echo if matches!(body, "echo" | "echo\n") => Ok(Data::Echo),
        Reply::Exposition => {
            let mut rows = Vec::new();
            for line in body.lines() {
                if line.len() > 262_144 {
                    return Err(Error::Limit);
                }
                if !line.is_empty() && !line.starts_with('#') {
                    push(
                        &mut rows,
                        sample(line)?,
                        p.bounds.items.min(p.bounds.points),
                    )?;
                }
            }
            Ok(Data::Federation(rows))
        }
        _ => Err(Error::Response),
    }
}
