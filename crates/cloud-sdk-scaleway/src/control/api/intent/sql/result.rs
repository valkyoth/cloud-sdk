use super::*;

fn regional(s: Subject<'_>, item: &Value, kind: &str, key: &Value) -> Result<()> {
    let Locality::Regional(region) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    equal(item.required("region")?, region.as_str())?;
    if let Some(raw) = item.get("srn")? {
        raw.with_text(|name| {
            // Only the ListVersions decoder admits an empty SRN. This
            // sentinel is not an identifier; the region still has to match.
            if kind == "versions" && name.is_empty() {
                return Ok(());
            }
            let resource = Srn::parse(name).map_err(|_| ContractError::Value)?;
            resource
                .verify_scope(
                    s.destination.service(),
                    s.destination.locality(),
                    None,
                    kind,
                )
                .map_err(|_| ContractError::Scope)?;
            equal(key, resource.resource_id())
        })??;
    }
    Ok(())
}

fn resource(s: Subject<'_>, item: &Value, kind: &str, path: &str) -> Result<()> {
    let actual = item.required("id")?;
    actual.with_text(id)??;
    if let Some(expected) = s.path(path) {
        echo(actual, expected)?;
    }
    regional(s, item, kind, actual)?;
    let project = s.account().project().ok_or(ContractError::Scope)?;
    equal(item.required("project_id")?, project.as_str())?;
    let org = item.required("organization_id")?;
    org.with_text(id)??;
    if let Some(expected) = s.account().organization() {
        equal(org, expected.as_str())?;
    }
    item.required("status")?;
    Ok(())
}

pub(super) fn version(s: Subject<'_>, item: &Value) -> Result<()> {
    let name = item.required("name")?;
    name.with_text(major)??;
    if let Some(filter) = s.get("version") {
        echo(name, filter)?;
    }
    regional(s, item, "versions", name)
}

pub(super) fn database(s: Subject<'_>, item: &Value) -> Result<()> {
    resource(s, item, "databases", "database_id")?;
    let name = item.required("name")?;
    if !name.with_text(|v| !v.trim().is_empty() && !v.contains(char::is_control))? {
        return Err(ContractError::Value);
    }
    if let Some(asked) = input::find(s.fields, Location::Body, "name") {
        echo(name, asked)?;
    }
    let minimum = validation::unsigned(item.required("cpu_min")?)?;
    let maximum = validation::unsigned(item.required("cpu_max")?)?;
    bounds(minimum, maximum)?;
    if let Some(current) = item.get("cpu_current")?
        && validation::unsigned(current)? > 15
    {
        return Err(ContractError::Limit);
    }
    if s.get("cpu_min").is_some() || s.get("cpu_max").is_some() {
        let (floor, ceiling) = match s.intent.approval {
            Approval::Sql(
                SqlReview::Scale {
                    minimum, maximum, ..
                }
                | SqlReview::Create {
                    minimum, maximum, ..
                },
            ) => (minimum, maximum),
            _ => return Err(ContractError::Intent),
        };
        if (minimum, maximum) != (floor.into(), ceiling.into()) {
            return Err(ContractError::Scope);
        }
    }
    if let Some(v) = item.get("version")? {
        version(s, v)?;
    } else if s.get("version").is_some() {
        return Err(ContractError::Missing);
    }
    Ok(())
}

pub(super) fn backup(s: Subject<'_>, item: &Value) -> Result<()> {
    resource(s, item, "backups", "backup_id")?;
    let db = item.required("database_id")?;
    db.with_text(id)??;
    if let Some(expected) = s.query("database_id") {
        echo(db, expected)?;
    }
    Ok(())
}

pub(super) fn list(
    s: Subject<'_>,
    data: &Value,
    key: &str,
    validate: fn(Subject<'_>, &Value) -> Result<()>,
) -> Result<()> {
    let items = data.required(key)?.array()?;
    // The checked API admits at most one 100-item SQL page.
    if items.len() > 100 {
        return Err(ContractError::Limit);
    }
    let unique = if key == "versions" { "name" } else { "id" };
    for (i, item) in items.iter().enumerate() {
        validate(s, item)?;
        item.required(unique)?.with_text(|v| {
            for earlier in items.iter().take(i) {
                if earlier.required(unique)?.with_text(|other| other == v)? {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        })??;
    }
    Ok(())
}
