use super::*;

pub(super) fn valid(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(ContractError::Value)
}

pub(super) fn bound(count: usize, maximum: usize) -> Result<()> {
    (count <= maximum).then_some(()).ok_or(ContractError::Limit)
}

pub(super) fn exact(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(ContractError::Scope)
}

pub(super) fn consent(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(ContractError::Intent)
}

pub(super) fn label(text: &str) -> Result<()> {
    bound(text.len(), 256)?;
    valid(!text.trim().is_empty() && !text.contains(char::is_control))
}

pub(super) fn token(value: &str) -> Result<()> {
    label(value)?;
    valid(ResourceName::new(value).is_ok())
}

pub(super) fn text<'a>(s: Subject<'a>, name: &str) -> Result<&'a str> {
    s.get(name).ok_or(ContractError::Missing)?.text()
}

pub(super) fn field<'a>(fields: &'a [Assigned<'a>], name: &str) -> Option<&'a Part<'a>> {
    input::find(fields, Location::Body, name)
}

pub(super) fn required<'a>(fields: &'a [Assigned<'a>], name: &str) -> Result<&'a Part<'a>> {
    field(fields, name).ok_or(ContractError::Missing)
}

pub(super) fn object<'a>(part: &'a Part<'a>) -> Result<&'a [Assigned<'a>]> {
    match part {
        Part::Object(items) if !items.iter().any(|f| matches!(f.part, Part::Null)) => Ok(items),
        _ => Err(ContractError::Value),
    }
}

pub(super) fn array<'a>(part: &'a Part<'a>) -> Result<&'a [Part<'a>]> {
    match part {
        Part::Array(items) => Ok(items),
        _ => Err(ContractError::Value),
    }
}

pub(super) fn boolean(part: &Part<'_>) -> Result<bool> {
    match part {
        Part::Bool(x) => Ok(*x),
        _ => Err(ContractError::Value),
    }
}

pub(super) fn optional<'a>(value: &'a Value, key: &str) -> Result<Option<&'a Value>> {
    Ok(value.get(key)?.filter(|x| x.kind() != Json::Null))
}

pub(super) fn same(observed: Observed<'_>, expected: &str) -> Result<()> {
    exact(observed.inspect(|x| x == expected)?)
}

pub(super) fn unchanged(observed: Observed<'_>, returned: &Value) -> Result<()> {
    observed.inspect(|x| equal(returned, x))?
}

pub(super) fn project(s: Subject<'_>) -> Result<ProjectId<'_>> {
    s.account().project().ok_or(ContractError::Scope)
}

pub(super) fn selection(s: Subject<'_>) -> Result<()> {
    // Don't broaden a project-bound client to every project in the organization.
    if s.account().project().is_some() {
        exact(s.query("project_id").is_some())
    } else {
        exact(s.query("organization_id").is_some())
    }
}

pub(super) fn check_tags(tags: &[Part<'_>], filter: bool) -> Result<()> {
    bound(tags.len(), 128)?;
    valid(!filter || !tags.is_empty())?;
    for (i, item) in tags.iter().enumerate() {
        let tag = item.text()?;
        label(tag)?;
        valid(
            tag.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-/=+@ ".contains(&b)),
        )?;
        if tags.iter().take(i).any(|p| p.text() == Ok(tag)) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

pub(super) fn unique(items: &[Value], key: Option<&str>, max: usize) -> Result<()> {
    bound(items.len(), max)?;
    fn member<'a>(item: &'a Value, key: Option<&str>) -> Result<&'a Value> {
        match key {
            Some(k) => Ok(item.required(k)?),
            None => Ok(item),
        }
    }
    for (i, item) in items.iter().enumerate() {
        member(item, key)?.with_text(|v| {
            label(v)?;
            for other in items.iter().take(i) {
                if member(other, key)?.with_text(|x| x == v)? {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        })??;
    }
    Ok(())
}

pub(super) fn page<'a>(
    s: Subject<'_>,
    data: &'a Value,
    key: &str,
    identity: Option<&str>,
) -> Result<&'a [Value]> {
    let rows = data.required(key)?.array()?;
    bound(rows.len(), 100)?;
    let total = i128::from(validation::unsigned(data.required("total_count")?)?);
    let count = i128::try_from(rows.len()).map_err(|_| ContractError::Limit)?;
    let mut through = count;
    if let Some(size) = s.query("page_size") {
        let size = size.integer()?;
        if count > size {
            return Err(ContractError::Limit);
        }
        let page = s.query("page").map(Part::integer).transpose()?.unwrap_or(1);
        if count > 0 {
            through = page
                .checked_sub(1)
                .and_then(|n| n.checked_mul(size))
                .and_then(|n| n.checked_add(count))
                .ok_or(ContractError::Limit)?;
        }
    }
    valid(through <= total)?;
    if identity.is_some() {
        unique(rows, identity, 100)?;
    }
    Ok(rows)
}

pub(super) fn regional(data: &Value) -> Result<()> {
    equal(data.required("region")?, "fr-par")?;
    let time = |key| -> Result<Option<Timestamp>> {
        optional(data, key)?
            .map(|v| Ok(v.with_text(Timestamp::parse)??))
            .transpose()
    };
    if let (Some(a), Some(b)) = (time("created_at")?, time("updated_at")?) {
        valid(a <= b)?;
    }
    Ok(())
}

pub(super) fn resource(s: Subject<'_>, data: &Value, kind: &str) -> Result<()> {
    regional(data)?;
    check_account(s.account(), data)?;
    data.required("project_id")?;
    data.required("name")?.with_text(label)??;
    let id = data.required("id")?;
    if let Some(srn) = data.get("srn")? {
        srn.with_text(|v| {
            let resource = Srn::parse(v).map_err(|_| ContractError::Value)?;
            resource
                .verify_scope(
                    cloud_sdk::service_id!("inference"),
                    s.destination.locality(),
                    None,
                    kind,
                )
                .map_err(|_| ContractError::Scope)?;
            equal(id, resource.resource_id())
        })??;
    }
    let tags = data
        .get("tags")?
        .map(Value::array)
        .transpose()?
        .unwrap_or_default();
    unique(tags, None, 128)?;
    if let Some(filter) = s.query("tags") {
        for requested in array(filter)? {
            exact(tags.iter().any(|tag| echo(tag, requested).is_ok()))?;
        }
    }
    if let Some(message) = optional(data, "error_message")? {
        message.with_text(|v| bound(v.len(), 16_384))??;
    }
    Ok(())
}
