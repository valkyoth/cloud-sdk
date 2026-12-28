use super::*;

pub(super) fn present<'a>(data: &'a Value, key: &str) -> Result<Option<&'a Value>> {
    Ok(data.get(key)?.filter(|v| v.kind() != Json::Null))
}
pub(super) fn protected(data: &Value) -> Result<()> {
    for name in [
        "password",
        "access_token",
        "secret_key",
        "secret_access_key",
        "access_key",
        "credentials",
        "private_key",
    ] {
        valid(data.get(name)?.is_none())?;
    }
    Ok(())
}
pub(super) fn same(a: &Value, b: &Value) -> Result<bool> {
    Ok(a.with_text(|v| b.with_text(|other| v == other))??)
}
pub(super) fn returned(s: Subject<'_>, data: &Value, key: &str) -> Result<()> {
    if let Some(part) = s.get(key) {
        let actual = data.required(key)?;
        if let Part::Bool(flag) = part {
            scope(actual.boolean()? == *flag)?;
        } else {
            echo(actual, part)?;
        }
    }
    Ok(())
}
pub(super) fn number(data: &Value, key: &str) -> Result<u32> {
    u32::try_from(validation::unsigned(data.required(key)?)?).map_err(|_| ContractError::Value)
}
pub(super) fn timestamp(data: &Value, field: &str) -> Result<Option<Timestamp>> {
    present(data, field)?
        .map(|v| Ok(v.with_text(Timestamp::parse)??))
        .transpose()
}
pub(super) fn chronology(data: &Value, fields: &[&str]) -> Result<()> {
    let mut previous = None;
    for name in fields {
        if let Some(value) = timestamp(data, name)? {
            valid(previous.is_none_or(|v| v <= value))?;
            previous = Some(value);
        }
    }
    Ok(())
}
pub(super) fn project(s: Subject<'_>, data: &Value) -> Result<()> {
    data.required("project_id")?.with_text(id)??;
    check_account(s.account(), data)
}

pub(super) fn resource(s: Subject<'_>, data: &Value, kind: &str, key: &Value) -> Result<()> {
    protected(data)?;
    check_account(s.account(), data)?;
    if let Some(region) = present(data, "region")? {
        equal(region, locality(s)?.as_str())?;
    }
    if let Some(value) = present(data, "srn")? {
        let parent = match kind {
            "users" | "databases" => Some(("deployments", required(s, "deployment_id")?)),
            _ => None,
        };
        value.with_text(|v| {
            if let Some((observed, id)) = validation::lab_reference(v) {
                scope(
                    s.destination.service().as_str() == "datalab"
                        && locality(s)? == Region::FrPar
                        && observed == kind
                        && parent.is_none(),
                )?;
                equal(data.required("region")?, "fr-par")?;
                return equal(key, id);
            }
            let srn = Srn::parse(v).map_err(|_| ContractError::Value)?;
            srn.verify_scope(
                s.destination.service(),
                s.destination.locality(),
                parent,
                kind,
            )
            .map_err(|_| ContractError::Scope)?;
            equal(key, srn.resource_id())
        })??;
    }
    Ok(())
}

pub(super) fn entity(s: Subject<'_>, data: &Value, kind: &str, path: &str) -> Result<()> {
    let key = data.required("id")?;
    key.with_text(id)??;
    if let Some(expected) = s.path(path) {
        echo(key, expected)?;
    }
    chronology(data, &["created_at", "updated_at"])?;
    resource(s, data, kind, key)
}

pub(super) fn named(s: Subject<'_>, data: &Value) -> Result<()> {
    data.required("name")?.with_text(label)??;
    // Query names can be patterns, never an identity. Body and path names are exact.
    if s.query("name").is_none() {
        returned(s, data, "name")?;
    }
    if let Some(description) = present(data, "description")? {
        description.with_text(|v| document(v, 4096))??;
    }
    returned(s, data, "description")
}

pub(super) fn tags(s: Subject<'_>, data: &Value) -> Result<()> {
    let tags = match present(data, "tags")? {
        Some(value) => value.array()?,
        None if s.get("tags").is_none() => return Ok(()),
        None => return Err(ContractError::Missing),
    };
    unique(tags, None, 64)?;
    if let Some(Part::Array(items)) = s.get("tags") {
        if s.query("tags").is_none() {
            scope(tags.len() == items.len())?;
        }
        for item in items {
            let value = item.text()?;
            let mut found = false;
            for tag in tags {
                found |= tag.with_text(|v| v == value)?;
            }
            scope(found)?;
        }
    }
    Ok(())
}

fn unique(items: &[Value], key: Option<&str>, max: usize) -> Result<()> {
    bound(items.len(), max)?;
    for (i, item) in items.iter().enumerate() {
        let value = if let Some(key) = key {
            item.required(key)?
        } else {
            item
        };
        // Bound each decoded key before comparing it with earlier rows.
        value.with_text(|v| text(v, 128))??;
        for previous in items.iter().take(i) {
            let other = if let Some(key) = key {
                previous.required(key)?
            } else {
                previous
            };
            if same(value, other)? {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn collection<'a>(
    data: &'a Value,
    field: &str,
    key: &str,
    max: usize,
) -> Result<&'a [Value]> {
    let items = data.required(field)?.array()?;
    unique(items, Some(key), max)?;
    Ok(items)
}
pub(super) fn page(
    data: &Value,
    field: &str,
    key: &str,
    mut visit: impl FnMut(&Value) -> Result<()>,
) -> Result<()> {
    let items = collection(data, field, key, 100)?;
    let count = u64::try_from(items.len()).map_err(|_| ContractError::Limit)?;
    valid(validation::unsigned(data.required("total_count")?)? >= count)?;
    for item in items {
        visit(item)?;
    }
    Ok(())
}
