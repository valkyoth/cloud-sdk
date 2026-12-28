use super::*;
use review::Users;

const MAX_ROLES: usize = 64;

pub(super) fn username(value: &str) -> Result<()> {
    limit(value.len(), 63)?;
    valid(
        value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
            && value
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || matches!(v, b'_' | b'-' | b'$')),
    )
}

pub(super) fn user_request(s: Subject<'_>) -> Result<()> {
    username(field(s, "name")?.text()?)
}

pub(super) fn database(value: &str) -> Result<()> {
    limit(value.len(), 63)?;
    label(value)?;
    valid(!value.contains(['/', '\\', '.', ' ', '"', '$', '*', '<', '>', ':', '|', '?']))
}

fn grant(role: &str, db: Option<&str>) -> Result<bool> {
    valid(matches!(role, "read" | "read_write" | "db_admin" | "sync"))?;
    if let Some(name) = db {
        database(name)?;
    }
    Ok(role != "read"
        || db.is_none_or(|name| {
            ["admin", "config", "local"]
                .iter()
                .any(|system| name.eq_ignore_ascii_case(system))
        }))
}

fn wanted<'a>(item: &'a Part<'a>, t: Track) -> Result<(&'a str, Option<&'a str>)> {
    let name = member(item, t.key("database_name", "database"))?;
    let db = match (name, member(item, "any_database")?) {
        (Some(Part::Text(db)), None) => Some(*db),
        (None, Some(Part::Bool(true))) => None,
        _ => return Err(ContractError::Combination),
    };
    Ok((required(item, "role")?.text()?, db))
}

pub(super) fn roles(s: Subject<'_>, t: Track, elevated: bool, revoke: bool) -> Result<()> {
    username(field(s, "user_name")?.text()?)?;
    let values = parts(s, "roles")?;
    limit(values.len(), MAX_ROLES)?;
    let mut high = false;
    for (i, item) in values.iter().enumerate() {
        let (role, db) = wanted(item, t)?;
        high |= grant(role, db)?;
        for other in values.iter().take(i) {
            let (prior, scope) = wanted(other, t)?;
            if role == prior && (scope == db || scope.is_none() || db.is_none()) {
                return Err(ContractError::Duplicate);
            }
        }
    }
    consent(elevated == high && revoke == values.is_empty())
}

fn scope(item: &Value, t: Track) -> Result<Option<&Value>> {
    valid(present(item, t.key("database", "database_name"))?.is_none())?;
    let db = present(item, t.key("database_name", "database"))?;
    match (db, present(item, "any_database")?) {
        (Some(value), None) => {
            value.with_text(database)??;
            Ok(Some(value))
        }
        (None, Some(all)) if all.boolean()? => Ok(None),
        _ => Err(ContractError::Combination),
    }
}

fn validate(t: Track, items: &[Value]) -> Result<()> {
    limit(items.len(), MAX_ROLES)?;
    for (i, item) in items.iter().enumerate() {
        let db = scope(item, t)?;
        let role = item.required("role")?;
        role.with_text(|v| grant(v, None))??;
        for previous in items.iter().take(i) {
            if same_text(role, previous.required("role")?)? {
                let prior = scope(previous, t)?;
                if match (db, prior) {
                    (Some(a), Some(b)) => same_text(a, b)?,
                    (None, None) => true,
                    _ => false,
                } {
                    return Err(ContractError::Duplicate);
                }
            }
        }
    }
    Ok(())
}

fn replaced(s: Subject<'_>, t: Track, items: &[Value]) -> Result<()> {
    let desired = parts(s, "roles")?;
    scoped(items.len() == desired.len())?;
    for entry in desired {
        let (role, db) = wanted(entry, t)?;
        let mut found = false;
        for item in items {
            if item.required("role")?.with_text(|v| v == role)? {
                found |= match (scope(item, t)?, db) {
                    (Some(actual), Some(name)) => actual.with_text(|v| v == name)?,
                    (None, None) => true,
                    _ => false,
                };
            }
        }
        scoped(found)?;
    }
    Ok(())
}

// A password-only change must not silently add or remove a grant. Compare
// checked sets, not list order, retaining the original protected storage.
fn contains(
    t: Track,
    items: &[Value],
    role: Observed<'_>,
    db: Presence<Observed<'_>>,
) -> Result<()> {
    for item in items {
        let matches = match (scope(item, t)?, db) {
            (Some(actual), Presence::Value(expected)) => {
                expected.inspect(|n| actual.with_text(|v| v == n))??
            }
            (None, Presence::Absent | Presence::Null) => true,
            _ => false,
        };
        if matches && role.inspect(|r| item.required("role")?.with_text(|v| v == r))?? {
            return Ok(());
        }
    }
    Err(ContractError::Scope)
}

pub(super) fn existing(
    s: Subject<'_>,
    t: Track,
    r: &MongoDbReview<'_>,
    actual: Option<&[Value]>,
) -> Result<()> {
    let name = s
        .get("user_name")
        .or_else(|| s.get("name"))
        .ok_or(ContractError::Missing)?
        .text()?;
    macro_rules! page {
        ($m:ident, $response:expr, $db:ident) => {{
            let users = $response
                .data()?
                .get($m::ListUsersResponse::USERS)?
                .required()?;
            for row in users.iter() {
                let user = row?;
                if !user
                    .get($m::User::NAME)?
                    .required()?
                    .inspect(|v| v == name)?
                {
                    continue;
                }
                if let Some(items) = actual {
                    let before = user.get($m::User::ROLES)?.required()?;
                    scoped(items.len() == before.len())?;
                    for entry in before.iter() {
                        let grant = entry?;
                        contains(
                            t,
                            items,
                            grant.get($m::UserRoleOutput::ROLE)?.required()?,
                            grant.get($m::UserRoleOutput::$db)?,
                        )?;
                    }
                }
                return Ok(());
            }
            Err(ContractError::Scope)
        }};
    }
    match (t, r.users.ok_or(ContractError::Intent)?) {
        (Track::Stable, Users::Stable(response)) => page!(v1, response, DATABASE_NAME),
        (Track::Alpha, Users::Alpha(response)) => page!(alpha, response, DATABASE),
        _ => Err(ContractError::Scope),
    }
}

pub(super) fn user(s: Subject<'_>, t: Track, op: &str, data: &Value) -> Result<()> {
    let name = data.required("name")?;
    name.with_text(username)??;
    if let Some(target) = s.get("user_name").or_else(|| s.get("name")) {
        echo(name, target)?;
    }
    let items = data.required("roles")?.array()?;
    validate(t, items)?;
    match op {
        "ListUsers" => Ok(()),
        "CreateUser" => scoped(items.is_empty()),
        "UpdateUser" => existing(s, t, approval(s.intent)?, Some(items)),
        "SetUserRole" => replaced(s, t, items),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn certificate(data: &Value) -> Result<()> {
    data.required("name")?.with_text(|file| {
        label(file)?;
        valid(!matches!(file, "." | "..") && !file.contains(['/', '\\', ':']))
    })??;
    data.required("content_type")?.with_text(|mime| {
        label(mime)?;
        let base = mime.split(';').next().ok_or(ContractError::Value)?;
        valid(matches!(
            base,
            "application/x-pem-file"
                | "application/pem-certificate-chain"
                | "application/x-x509-ca-cert"
                | "application/octet-stream"
                | "application/pkix-cert"
                | "text/plain"
        ))
    })??;
    // The generated Base64 rule has already validated the encoding.
    let bytes = data.required("content")?.with_text(str::len)?;
    limit(bytes, 262_144)?;
    valid(bytes != 0)
}
