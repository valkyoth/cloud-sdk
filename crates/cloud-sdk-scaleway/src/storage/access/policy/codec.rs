use super::*;
use json::{Json, Map};

fn subject(id: Text) -> Result<Principal> {
    let (kind, uuid) = id.as_str().split_once(':').ok_or(Error::Response)?;
    match kind {
        "application_id" => Ok(Principal::Application(Text::new(uuid)?)),
        "user_id" => Ok(Principal::User(Text::new(uuid)?)),
        _ => Err(Error::Unsupported),
    }
}

fn principals(raw: Json) -> Result<Principals> {
    match raw {
        Json::String(v) if v.as_str() == "*" => Ok(Principals::Everyone),
        Json::Object(mut m) => {
            let ids = m.field("SCW")?.strings(subject)?;
            m.end()?;
            Ok(Principals::Scw(ids))
        }
        _ => Err(Error::Response),
    }
}

fn resource(bucket: &str, r: Text) -> Result<Resource> {
    match r.as_str().strip_prefix(bucket) {
        Some("") => Ok(Resource::Bucket),
        Some("/*") => Ok(Resource::Objects),
        Some(tail) => {
            let p = tail
                .strip_prefix('/')
                .and_then(|s| s.strip_suffix("/*"))
                .ok_or(Error::Scope)?;
            Ok(Resource::Prefix(Text::new(p)?))
        }
        None => Err(Error::Scope),
    }
}

fn statement(bucket: &str, mut m: Map) -> Result<Statement> {
    if m.field("Effect")?.text()?.as_str() != "Allow" {
        return Err(Error::Unsupported);
    }
    let sid = m.take("Sid").map(Json::text).transpose()?;
    let principals = principals(m.field("Principal")?)?;
    let actions = m
        .field("Action")?
        .strings(|t| Permission::parse(t.as_str()))?;
    let resources = m.field("Resource")?.strings(|r| resource(bucket, r))?;
    let mut conditions = Vec::new();
    if let Some(raw) = m.take("Condition") {
        for (op, group) in raw.object()?.0 {
            let operator = Operator::parse(op.as_str())?;
            for (name, raw) in group.object()?.0 {
                if conditions.len() >= 32 {
                    return Err(Error::Limit);
                }
                let key = Key::parse(name.as_str())?;
                let values = raw.strings(Ok)?;
                conditions.try_reserve(1)?;
                conditions.push(Condition {
                    operator,
                    key,
                    values,
                });
            }
        }
    }
    m.end()?;
    Ok(Statement {
        sid,
        principals,
        actions,
        resources,
        conditions,
    })
}

pub(super) fn decode(client: Storage<'_>, body: &[u8]) -> Result<Policy> {
    let bucket = client.bucket().ok_or(Error::Scope)?.as_str();
    let mut doc = json::document(body)?;
    if doc.field("Version")?.text()?.as_str() != VERSION {
        return Err(Error::Unsupported);
    }
    let id = doc.take("Id").map(Json::text).transpose()?;
    let list = doc.field("Statement")?.array()?;
    doc.end()?;
    let mut statements = reserve(list.len())?;
    for raw in list {
        statements.push(statement(bucket, raw.object()?)?);
    }
    let policy = Policy { id, statements };
    policy.intent()?;
    Ok(policy)
}

// Stream the fixed structure into the bounded, cleared buffer. Variable
// strings always go through serde_json; only closed tokens are written raw.
fn quote(out: &mut Build, value: &str) -> Result<()> {
    let mut encoded = serde_json::to_string(value).map_err(|_| Error::Input)?;
    let result = out.write_str(&encoded);
    cloud_sdk_sanitization::sanitize_string(&mut encoded);
    Ok(result?)
}

fn sep(out: &mut Build, index: usize) -> Result<()> {
    if index != 0 {
        out.write_char(',')?;
    }
    Ok(())
}

fn write_conditions(out: &mut Build, items: &[Condition]) -> Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    out.write_str(",\"Condition\":{")?;
    for (i, c) in items.iter().enumerate() {
        let operator = c.operator;
        if items.iter().take(i).any(|p| p.operator == operator) {
            continue;
        }
        sep(out, i)?;
        write!(out, "\"{}\":{{", operator.token())?;
        for (j, cond) in items.iter().filter(|v| v.operator == operator).enumerate() {
            sep(out, j)?;
            write!(out, "\"{}\":", cond.key.token())?;
            if cond.values.len() > 1 {
                out.write_char('[')?;
            }
            for (n, item) in cond.values.iter().enumerate() {
                sep(out, n)?;
                quote(out, item.as_str())?;
            }
            if cond.values.len() > 1 {
                out.write_char(']')?;
            }
        }
        out.write_char('}')?;
    }
    out.write_char('}')?;
    Ok(())
}

fn write_statement(out: &mut Build, bucket: &str, s: &Statement) -> Result<()> {
    out.write_str("{\"Effect\":\"Allow\"")?;
    if let Some(sid) = &s.sid {
        out.write_str(",\"Sid\":")?;
        quote(out, sid.as_str())?;
    }
    out.write_str(",\"Principal\":")?;
    match &s.principals {
        Principals::Everyone => out.write_str("\"*\"")?,
        Principals::Scw(ids) => {
            out.write_str("{\"SCW\":[")?;
            for (i, subject) in ids.iter().enumerate() {
                sep(out, i)?;
                let (kind, id) = match subject {
                    Principal::Application(id) => ("application_id", id),
                    Principal::User(id) => ("user_id", id),
                };
                // UUID validation ran before encoding.
                write!(out, "\"{kind}:{}\"", id.as_str())?;
            }
            out.write_str("]}")?;
        }
    }
    out.write_str(",\"Action\":[")?;
    for (i, a) in s.actions.iter().enumerate() {
        sep(out, i)?;
        write!(out, "\"{}\"", a.token())?;
    }
    out.write_str("],\"Resource\":[")?;
    for (i, r) in s.resources.iter().enumerate() {
        sep(out, i)?;
        let mut path = Build::new(1100);
        path.write_str(bucket)?;
        match r {
            Resource::Bucket => (),
            Resource::Objects => path.write_str("/*")?,
            Resource::Prefix(p) => write!(path, "/{}/*", p.as_str())?,
        }
        quote(out, path.0.as_str())?;
    }
    out.write_char(']')?;
    write_conditions(out, &s.conditions)?;
    out.write_char('}')?;
    Ok(())
}

pub(super) fn encode(client: Storage<'_>, policy: &Policy) -> Result<Text> {
    let bucket = client.bucket().ok_or(Error::Scope)?.as_str();
    let mut out = Build::new(LIMIT);
    write!(out, "{{\"Version\":\"{VERSION}\"")?;
    if let Some(id) = &policy.id {
        out.write_str(",\"Id\":")?;
        quote(&mut out, id.as_str())?;
    }
    out.write_str(",\"Statement\":[")?;
    for (i, s) in policy.statements.iter().enumerate() {
        sep(&mut out, i)?;
        write_statement(&mut out, bucket, s)?;
    }
    out.write_str("]}")?;
    Ok(out.0)
}
