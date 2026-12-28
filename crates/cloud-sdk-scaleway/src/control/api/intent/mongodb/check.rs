use super::*;

pub(super) fn limit(n: usize, max: usize) -> Result<()> {
    if n > max {
        return Err(ContractError::Limit);
    }
    Ok(())
}

pub(super) fn valid(test: bool) -> Result<()> {
    test.then_some(()).ok_or(ContractError::Value)
}

pub(super) fn scoped(test: bool) -> Result<()> {
    test.then_some(()).ok_or(ContractError::Scope)
}

pub(super) fn consent(test: bool) -> Result<()> {
    test.then_some(()).ok_or(ContractError::Intent)
}

pub(super) fn label(text: &str) -> Result<()> {
    limit(text.len(), 255)?;
    valid(!text.is_empty() && text.trim() == text && !text.contains(char::is_control))
}

pub(super) fn uuid(text: &str) -> Result<()> {
    valid(ResourceId::new(text).is_ok())
}

pub(super) fn require_project(s: Subject<'_>) -> Result<()> {
    scoped(s.query("project_id").is_some())
}

pub(super) fn inputs(s: Subject<'_>) -> Result<()> {
    for pair in s.fields {
        let key = pair.field.name;
        match &pair.part {
            Part::Null => return Err(ContractError::Value),
            Part::Text(id) if key.ends_with("_id") => uuid(id)?,
            Part::Text(pw) if key == "password" => {
                limit(pw.len(), 1024)?;
                valid(!pw.trim().is_empty() && !pw.contains(char::is_control))?;
            }
            Part::Text(value) => label(value)?,
            Part::Array(tags) if key == "tags" => {
                limit(tags.len(), 64)?;
                for (i, item) in tags.iter().enumerate() {
                    let tag = item.text()?;
                    label(tag)?;
                    if tags.iter().take(i).any(|other| other.text() == Ok(tag)) {
                        return Err(ContractError::Duplicate);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn field<'a>(s: Subject<'a>, name: &str) -> Result<&'a Part<'a>> {
    s.get(name).ok_or(ContractError::Missing)
}

pub(super) fn member<'a>(object: &'a Part<'a>, name: &str) -> Result<Option<&'a Part<'a>>> {
    let Part::Object(fields) = object else {
        return Err(ContractError::Value);
    };
    Ok(input::find(fields, Location::Body, name))
}

pub(super) fn required<'a>(object: &'a Part<'a>, name: &str) -> Result<&'a Part<'a>> {
    member(object, name)?.ok_or(ContractError::Missing)
}

pub(super) fn parts<'a>(s: Subject<'a>, name: &str) -> Result<&'a [Part<'a>]> {
    let Part::Array(values) = field(s, name)? else {
        return Err(ContractError::Value);
    };
    Ok(values)
}

pub(super) fn present<'a>(data: &'a Value, name: &str) -> Result<Option<&'a Value>> {
    Ok(data.get(name)?.filter(|v| v.kind() != Json::Null))
}

pub(super) fn when(data: &Value, name: &str) -> Result<Option<Timestamp>> {
    present(data, name)?
        .map(|v| Ok(v.with_text(Timestamp::parse)??))
        .transpose()
}

pub(super) fn observed(value: Observed<'_>, expected: &str) -> Result<()> {
    scoped(value.inspect(|v| v == expected)?)
}

pub(super) fn bind(value: &Value, expected: Observed<'_>) -> Result<()> {
    expected.inspect(|text| equal(value, text))?
}

pub(super) fn same_text(a: &Value, b: &Value) -> Result<bool> {
    Ok(a.with_text(|x| b.with_text(|y| x == y))??)
}

pub(super) fn unique(items: &[Value], key: &str) -> Result<()> {
    for (i, item) in items.iter().enumerate() {
        let v = item.required(key)?;
        v.with_text(label)??;
        for previous in items.iter().take(i) {
            if same_text(previous.required(key)?, v)? {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn identifier(s: Subject<'_>, data: &Value, kind: &str) -> Result<()> {
    let id = data.required("id")?;
    id.with_text(uuid)??;
    region(s, data.required("region")?)?;
    if let Some(value) = data.get("srn")? {
        value.with_text(|raw| {
            let srn = Srn::parse(raw).map_err(|_| ContractError::Value)?;
            scoped(
                srn.product() == "mongodb"
                    && srn.resource_type() == kind
                    && srn.locality() == s.destination.locality()
                    && srn.parent().is_none(),
            )?;
            equal(id, srn.resource_id())
        })??;
    }
    Ok(())
}

pub(super) fn region(s: Subject<'_>, value: &Value) -> Result<()> {
    let Locality::Regional(region) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    equal(value, region.as_str())
}

pub(super) fn name(s: Subject<'_>, data: &Value) -> Result<()> {
    let value = data.required("name")?;
    value.with_text(label)??;
    if let Some(part) = s.get("name") {
        if s.query("name").is_some() {
            let pattern = part.text()?;
            scoped(value.with_text(|name| name.contains(pattern))?)?;
        } else {
            echo(value, part)?;
        }
    }
    Ok(())
}

pub(super) fn reject_secrets(data: &Value) -> Result<()> {
    for key in [
        "password",
        "connection_string",
        "connection_uri",
        "credentials",
        "private_key",
    ] {
        valid(present(data, key)?.is_none())?;
    }
    Ok(())
}
