use super::*;

const LIMIT: usize = 16;

fn selection<'a>(item: &'a Part<'a>, t: Track) -> Result<Option<&'a str>> {
    match (
        member(item, t.key("public_network", "public"))?,
        member(item, "private_network")?,
    ) {
        (Some(Part::Object(_)), None) => Ok(None),
        (None, Some(private)) => {
            let id = required(private, "private_network_id")?.text()?;
            uuid(id)?;
            Ok(Some(id))
        }
        _ => Err(ContractError::Combination),
    }
}

pub(super) fn create(s: Subject<'_>, t: Track, public: bool) -> Result<()> {
    let choice = selection(field(s, "endpoint")?, t)?;
    consent(choice.is_none() == public)?;
    let count = source::endpoints(approval(s.intent)?, |_, prior| {
        let duplicate = match (choice, prior) {
            (None, None) => true,
            (Some(wanted), Some(observed)) => observed.inspect(|v| v == wanted)?,
            _ => false,
        };
        if duplicate {
            return Err(ContractError::Duplicate);
        }
        Ok(())
    })?;
    limit(count, LIMIT - 1)
}

pub(super) fn provision(s: Subject<'_>, t: Track, public: bool) -> Result<()> {
    let endpoints = parts(s, "endpoints")?;
    limit(endpoints.len(), LIMIT)?;
    let mut exposed = endpoints.is_empty();
    for (i, item) in endpoints.iter().enumerate() {
        let choice = selection(item, t)?;
        exposed |= choice.is_none();
        for other in endpoints.iter().take(i) {
            if selection(other, t)? == choice {
                return Err(ContractError::Duplicate);
            }
        }
    }
    consent(public == exposed)
}

fn dns(name: &str) -> Result<()> {
    let name = name.strip_suffix('.').unwrap_or(name);
    limit(name.len(), 253)?;
    valid(name.split('.').all(|segment| {
        !segment.is_empty()
            && segment.len() <= 63
            && !segment.starts_with('-')
            && !segment.ends_with('-')
            && segment
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    }))
}

fn network(item: &Value, t: Track) -> Result<Option<&Value>> {
    let public = t.key("public_network", "public");
    valid(present(item, t.key("public", "public_network"))?.is_none())?;
    match (present(item, public)?, present(item, "private_network")?) {
        (Some(_), None) => Ok(None),
        (None, Some(private)) => {
            let id = private.required("private_network_id")?;
            id.with_text(uuid)??;
            Ok(Some(id))
        }
        _ => Err(ContractError::Combination),
    }
}

fn endpoint(s: Subject<'_>, t: Track, item: &Value, id: Option<&Value>) -> Result<()> {
    reject_secrets(item)?;
    check_account(s.account(), item)?;
    item.required("id")?.with_text(uuid)??;
    if let Some(parent) = item.get("instance_id")? {
        if let Some(value) = id {
            scoped(same_text(parent, value)?)?;
        } else {
            echo(parent, field(s, "instance_id")?)?;
        }
    }
    if let Some(r) = item.get("region")? {
        region(s, r)?;
    }
    valid((1..=65535).contains(&item.required("port")?.unsigned()?))?;
    if let Some(value) = item.get("dns_record")? {
        value.with_text(dns)??;
    }
    for key in ["ips", "dns_records"] {
        if let Some(list) = item.get(key)? {
            let values = list.array()?;
            limit(values.len(), 32)?;
            for v in values {
                if key == "ips" {
                    valid(v.with_text(|ip| ip.parse::<core::net::Ipv4Addr>().is_ok())?)?;
                } else {
                    v.with_text(dns)??;
                }
            }
        }
    }
    network(item, t)?;
    Ok(())
}

fn matches(item: &Value, t: Track, expected: &Part<'_>) -> Result<bool> {
    match (network(item, t)?, selection(expected, t)?) {
        (None, None) => Ok(true),
        (Some(id), Some(target)) => Ok(id.with_text(|v| v == target)?),
        _ => Ok(false),
    }
}

pub(super) fn created(s: Subject<'_>, t: Track, item: &Value) -> Result<()> {
    // A standalone endpoint has no parent field in either schema. Where
    // extra identity is present, bind it to the same instance too.
    endpoint(s, t, item, None)?;
    scoped(matches(item, t, field(s, "endpoint")?)?)?;
    let new = item.required("id")?;
    source::endpoints(approval(s.intent)?, |old, _| {
        scoped(old.inspect(|id| new.with_text(|v| v != id))??)
    })?;
    Ok(())
}

fn unchanged(r: &MongoDbReview<'_>, t: Track, items: &[Value]) -> Result<()> {
    let count = source::endpoints(r, |old, private| {
        for item in items {
            let id = item.required("id")?;
            if old.inspect(|value| id.with_text(|v| v == value))?? {
                return match (private, network(item, t)?) {
                    (Some(before), Some(after)) => bind(after, before),
                    (None, None) => Ok(()),
                    _ => Err(ContractError::Scope),
                };
            }
        }
        Err(ContractError::Scope)
    })?;
    scoped(count == items.len())
}

pub(super) fn check(s: Subject<'_>, t: Track, op: &str, data: &Value) -> Result<()> {
    let expected = if op == "CreateInstance" {
        Some(parts(s, "endpoints")?)
    } else {
        None
    };
    let Some(list) = data.get("endpoints")? else {
        return scoped(expected.is_none() && !matches!(op, "UpdateInstance" | "UpgradeInstance"));
    };
    let values = list.array()?;
    limit(values.len(), LIMIT)?;
    unique(values, "id")?;
    for (i, item) in values.iter().enumerate() {
        endpoint(s, t, item, Some(data.required("id")?))?;
        let current = network(item, t)?;
        for other in values.iter().take(i) {
            let duplicate = match (current, network(other, t)?) {
                (Some(a), Some(b)) => same_text(a, b)?,
                (None, None) => true,
                _ => false,
            };
            if duplicate {
                return Err(ContractError::Duplicate);
            }
        }
    }
    if matches!(op, "UpdateInstance" | "UpgradeInstance") {
        unchanged(approval(s.intent)?, t, values)?;
    }
    if let Some(wanted) = expected {
        if wanted.is_empty() {
            let [only] = values else {
                return Err(ContractError::Scope);
            };
            return scoped(network(only, t)?.is_none());
        }
        scoped(values.len() == wanted.len())?;
        for spec in wanted {
            let mut found = false;
            for item in values {
                found |= matches(item, t, spec)?;
            }
            scoped(found)?;
        }
    }
    Ok(())
}
