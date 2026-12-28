use super::*;

pub(super) fn present<'a>(data: &'a Value, key: &str) -> Result<Option<&'a Value>> {
    Ok(data.get(key)?.filter(|v| v.kind() != Json::Null))
}

pub(super) fn same(a: &Value, b: &Value) -> Result<bool> {
    Ok(a.with_text(|v| b.with_text(|w| v == w))??)
}

pub(super) fn returned(s: Subject<'_>, data: &Value, key: &str) -> Result<()> {
    if let Some(part) = s.get(key) {
        let v = data.required(key)?;
        if let Part::Bool(flag) = part {
            scope(v.boolean()? == *flag)?;
        } else {
            echo(v, part)?;
        }
    }
    Ok(())
}

pub(super) fn project(s: Subject<'_>, data: &Value) -> Result<()> {
    equal(
        data.required("project_id")?,
        s.account().project().ok_or(ContractError::Scope)?.as_str(),
    )?;
    if let Some(org) = s.account().organization() {
        equal(data.required("organization_id")?, org.as_str())?;
    }
    Ok(())
}

pub(super) fn parent(s: Subject<'_>, data: &Value, field: &str) -> Result<()> {
    data.required(field)?.with_text(id)??;
    returned(s, data, field)
}

pub(super) fn entity(s: Subject<'_>, data: &Value, path: &str, kind: &str) -> Result<()> {
    entity_key(s, data, path, kind, "id")
}

pub(super) fn entity_key(
    s: Subject<'_>,
    data: &Value,
    path: &str,
    kind: &str,
    key: &str,
) -> Result<()> {
    let key = data.required(key)?;
    key.with_text(id)??;
    if let Some(expected) = s.path(path) {
        echo(key, expected)?;
    }
    check_account(s.account(), data)?;
    if let Some(v) = present(data, "region")? {
        equal(v, locality(s)?.as_str())?;
    }
    if let Some(srn) = present(data, "srn")? {
        srn.with_text(|text| {
            let srn = Srn::parse(text).map_err(|_| ContractError::Value)?;
            srn.verify_scope(
                s.destination.service(),
                s.destination.locality(),
                None,
                kind,
            )
            .map_err(|_| ContractError::Scope)?;
            equal(key, srn.resource_id())
        })??;
    }
    Ok(())
}

pub(super) fn state(data: &Value) -> Result<Deployment> {
    let state = data.required("status")?.with_text(|v| {
        text(v, 64)?;
        Ok::<_, ContractError>(observe::state(v))
    })??;
    if state == Deployment::Ready
        && let Some(message) = present(data, "error_message")?
    {
        valid(message.with_text(str::is_empty)?)?;
    }
    Ok(state)
}

pub(super) fn name_field(s: Subject<'_>, data: &Value) -> Result<()> {
    data.required("name")?.with_text(name)??;
    if s.query("name").is_none() {
        returned(s, data, "name")?;
    }
    Ok(())
}

pub(super) fn collection<'a>(
    data: &'a Value,
    field: &str,
    max: usize,
    complete: bool,
) -> Result<&'a [Value]> {
    let items = data.required(field)?.array()?;
    bound(items.len(), max)?;
    let total = validation::unsigned(data.required("total_count")?)?;
    let count = u64::try_from(items.len()).map_err(|_| ContractError::Limit)?;
    valid(count <= total && (!complete || total == count))?;
    Ok(items)
}

pub(super) fn page(
    data: &Value,
    key: &str,
    mut visit: impl FnMut(&Value) -> Result<()>,
) -> Result<()> {
    let items = collection(data, key, 100, false)?;
    for (i, item) in items.iter().enumerate() {
        visit(item)?;
        let current = item.required("id")?;
        for other in items.iter().take(i) {
            if same(current, other.required("id")?)? {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn duration(s: Subject<'_>, data: &Value, key: &str, max: i64) -> Result<()> {
    if let Some(ttl) = present(data, key)? {
        let actual = ttl.with_text(|v| timeout(v, max))??;
        if let Some(expected) = optional(s, key)? {
            scope(actual == timeout(expected, max)?)?;
        }
    } else if s.get(key).is_some() {
        return Err(ContractError::Missing);
    }
    Ok(())
}

pub(super) fn list_text(s: Subject<'_>, data: &Value, key: &str) -> Result<()> {
    if s.get(key).is_none() {
        return Ok(());
    }
    let expected = array(s, key)?;
    let actual = data.required(key)?.array()?;
    scope(expected.len() == actual.len())?;
    for (v, part) in actual.iter().zip(expected) {
        echo(v, part)?;
    }
    Ok(())
}
