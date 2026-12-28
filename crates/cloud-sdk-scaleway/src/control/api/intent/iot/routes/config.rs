use super::*;

// A missing PATCH member retains the old value. Never treat a redacted
// password or the presence of header names as approval to move secrets.
fn changed<M: Model>(
    old: Option<&View<'_, M>>,
    set: Option<Subject<'_>>,
    field: Field<M, Text>,
    wanted: &str,
    default: Option<&str>,
) -> Result<bool> {
    let update = set.map(|s| text(s, field.name())).transpose()?.flatten();
    let matches = match old.map(|v| v.get(field)).transpose()? {
        Some(Presence::Value(v)) => v.inspect(|s| s == wanted)?,
        _ => default == Some(wanted),
    };
    if let Some(value) = update {
        same(value == wanted)?;
    } else {
        same(matches)?;
    }
    Ok(!matches)
}

fn current<'a, M: Model>(
    old: Option<&View<'a, m::Route>>,
    field: Field<m::Route, Object<M>>,
) -> Result<Option<View<'a, M>>> {
    old.map(|v| v.get(field)?.required()).transpose()
}

pub(super) fn effective(
    old: Option<&View<'_, m::Route>>,
    set: Option<Subject<'_>>,
    export: Export<'_>,
) -> Result<Credentials> {
    match export {
        Export::Bucket {
            region,
            bucket,
            prefix,
            overwrite,
        } => {
            use m::RouteS3Config as S;
            syntax::prefix(prefix)?;
            let previous = current(old, m::Route::S3_CONFIG)?;
            for (field, wanted, default) in [
                (S::BUCKET_REGION, region.as_str(), None),
                (S::BUCKET_NAME, bucket.as_str(), None),
                (S::OBJECT_PREFIX, prefix, Some("")),
                (
                    S::STRATEGY,
                    if overwrite {
                        "per_topic"
                    } else {
                        "per_message"
                    },
                    None,
                ),
            ] {
                changed(previous.as_ref(), set, field, wanted, default)?;
            }
            Ok(Credentials::None)
        }
        Export::Database {
            engine,
            host,
            port,
            database,
            user,
            query,
        } => {
            use m::RouteDatabaseConfig as D;
            syntax::database(engine, host, port, database, user, query)?;
            let previous = current(old, m::Route::DB_CONFIG)?;
            let before = previous.as_ref();
            let mut moved = false;
            for (field, wanted, default) in [
                (D::ENGINE, engine, Some("postgresql")),
                (D::HOST, host, None),
                (D::DBNAME, database, None),
                (D::USERNAME, user, None),
            ] {
                moved |= changed(before, set, field, wanted, default)?;
            }
            changed(before, set, D::QUERY, query, None)?;
            let number = u32::from(port);
            let port_changed =
                before.map(|v| v.get(D::PORT)?.required()).transpose()? != Some(number);
            if let Some(value) = set.and_then(|s| s.get("port")) {
                same(value.integer()? == i128::from(number))?;
            } else {
                same(!port_changed)?;
            }
            if let Some(secret) = set.and_then(|s| s.get("password")) {
                label(secret.text()?, 4096)?;
                return Ok(Credentials::DatabasePassword);
            }
            if moved || port_changed {
                return Err(ContractError::Intent);
            }
            Ok(Credentials::InspectRoute)
        }
        Export::Rest { verb, uri, headers } => {
            use m::RouteRestConfig as R;
            syntax::rest(verb, uri)?;
            let previous = current(old, m::Route::REST_CONFIG)?;
            let before = previous.as_ref();
            let moved = changed(before, set, R::URI, uri, None)?;
            let method = changed(before, set, R::VERB, verb, None)?;
            syntax::names(headers)?;
            if let Some(Part::Map(values)) = set.and_then(|s| s.get("headers")) {
                same(values.len() == headers.len())?;
                for (key, value) in values {
                    same(headers.contains(key))?;
                    syntax::header(key, value.text()?)?;
                }
                return Ok(Credentials::RestHeaders);
            }
            let mut count = 0usize;
            if let Some(route) = before
                && let Presence::Value(values) = route.get(R::HEADERS)?
            {
                values.visit(|key, _| {
                    same(headers.contains(&key))?;
                    count = count.saturating_add(1);
                    Ok(())
                })?;
            }
            same(count == headers.len())?;
            if count > 0 && (moved || method) {
                return Err(ContractError::Intent);
            }
            Ok(if count == 0 {
                Credentials::None
            } else {
                Credentials::InspectRoute
            })
        }
    }
}
