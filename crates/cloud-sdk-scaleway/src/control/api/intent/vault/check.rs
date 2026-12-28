use super::*;

pub(super) fn valid(condition: bool) -> Result<()> {
    condition.then_some(()).ok_or(ContractError::Value)
}
pub(super) fn scope(condition: bool) -> Result<()> {
    condition.then_some(()).ok_or(ContractError::Scope)
}
pub(super) fn confirm(condition: bool) -> Result<()> {
    condition.then_some(()).ok_or(ContractError::Intent)
}
pub(super) fn limit(n: usize, maximum: usize) -> Result<()> {
    (n <= maximum).then_some(()).ok_or(ContractError::Limit)
}
pub(super) fn locality(s: Subject<'_>) -> Result<Region> {
    match s.destination.locality() {
        Locality::Regional(region) => Ok(region),
        _ => Err(ContractError::Route),
    }
}
pub(super) fn optional<'a>(s: Subject<'a>, name: &str) -> Result<Option<&'a str>> {
    s.get(name).map(Part::text).transpose()
}
pub(super) fn required<'a>(s: Subject<'a>, name: &str) -> Result<&'a str> {
    optional(s, name)?.ok_or(ContractError::Missing)
}
pub(super) fn flag(s: Subject<'_>, name: &str) -> Result<bool> {
    match s.get(name) {
        Some(Part::Bool(v)) => Ok(*v),
        None => Err(ContractError::Missing),
        _ => Err(ContractError::Value),
    }
}
pub(super) fn nested<'a>(s: Subject<'a>, name: &str) -> Result<Option<Subject<'a>>> {
    match s.get(name) {
        Some(Part::Object(fields)) => {
            valid(!fields.is_empty() && fields.iter().all(|f| !matches!(f.part, Part::Null)))?;
            Ok(Some(Subject { fields, ..s }))
        }
        None => Ok(None),
        _ => Err(ContractError::Value),
    }
}
pub(super) fn filter(s: Subject<'_>, name: &str, check: impl Fn(&str) -> Result<()>) -> Result<()> {
    if let Some(Part::Array(items)) = s.get(name) {
        limit(items.len(), 64)?;
        valid(!items.is_empty() || s.query(name).is_none())?;
        for (i, item) in items.iter().enumerate() {
            let item = item.text()?;
            check(item)?;
            for other in items.iter().take(i) {
                if item == other.text()? {
                    return Err(ContractError::Duplicate);
                }
            }
        }
    }
    Ok(())
}
pub(super) fn selected(s: Subject<'_>, name: &str, actual: &Value) -> Result<()> {
    if let Some(Part::Array(items)) = s.get(name) {
        scope(actual.with_text(|v| items.iter().any(|part| part.text() == Ok(v)))?)?;
    }
    Ok(())
}
pub(super) fn label(value: &str) -> Result<()> {
    limit(value.len(), 255)?;
    valid(
        !matches!(value, "" | "." | "..")
            && value.trim() == value
            && !value.contains(['/', '\\'])
            && !value.contains(char::is_control),
    )
}
pub(super) fn tag(value: &str) -> Result<()> {
    limit(value.len(), 128)?;
    valid(!value.trim().is_empty() && !value.contains(char::is_control))
}
fn description(value: &str) -> Result<()> {
    limit(value.len(), 4096)?;
    valid(
        !value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')),
    )
}
pub(super) fn metadata(s: Subject<'_>) -> Result<()> {
    if let Some(name) = optional(s, "name")? {
        label(name)?;
    }
    if let Some(desc) = optional(s, "description")? {
        description(desc)?;
    }
    filter(s, "tags", tag)
}
pub(super) fn patch(s: Subject<'_>) -> Result<()> {
    if s.fields.iter().any(|f| f.field.location == Location::Body) {
        Ok(())
    } else {
        Err(ContractError::Missing)
    }
}
pub(super) fn present<'a>(v: &'a Value, name: &str) -> Result<Option<&'a Value>> {
    Ok(v.get(name)?.filter(|x| x.kind() != Json::Null))
}
pub(super) fn number(v: &Value, name: &str) -> Result<u32> {
    u32::try_from(v.required(name)?.unsigned()?).map_err(|_| ContractError::Value)
}
pub(super) fn time(v: &Value, name: &str) -> Result<Option<Timestamp>> {
    present(v, name)?
        .map(|t| Ok(t.with_text(Timestamp::parse)??))
        .transpose()
}
pub(super) fn dates(v: &Value) -> Result<()> {
    let created = time(v, "created_at")?;
    let updated = time(v, "updated_at")?;
    for field in [
        "rotated_at",
        "deletion_requested_at",
        "deleted_at",
        "created_at",
    ] {
        if let Some(t) = time(v, field)? {
            valid(created.is_none_or(|c| c <= t) && updated.is_none_or(|u| t <= u))?;
        }
    }
    if let (Some(a), Some(b)) = (time(v, "deletion_requested_at")?, time(v, "deleted_at")?) {
        valid(a <= b)?;
    }
    Ok(())
}
pub(super) fn id(text: &str) -> Result<()> {
    valid(ResourceId::new(text).is_ok())
}
pub(super) fn same(a: &Value, b: &Value) -> Result<bool> {
    Ok(a.with_text(|x| b.with_text(|y| x == y))??)
}
pub(super) fn unique(list: &[Value], field: Option<&str>, max: usize) -> Result<()> {
    limit(list.len(), max)?;
    fn pick<'a>(item: &'a Value, field: Option<&str>) -> Result<&'a Value> {
        match field {
            Some(key) => Ok(item.required(key)?),
            None => Ok(item),
        }
    }
    for (i, item) in list.iter().enumerate() {
        let a = pick(item, field)?;
        for other in list.iter().take(i) {
            let b = pick(other, field)?;
            let duplicate = if a.kind() == Json::Number {
                a.unsigned()? == b.unsigned()?
            } else {
                same(a, b)?
            };
            if duplicate {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

// The control decoder already checked types, depth and duplicate keys.
// Metadata must not turn into a carrier for unmodelled payload fields.
pub(super) fn strict<M: Model>(data: &Value) -> Result<()> {
    closed(M::definition(), data)
}

fn closed(def: &Definition, data: &Value) -> Result<()> {
    data.visit_fields(|name, _| {
        if def.fields.iter().any(|f| f.name == name) {
            Ok(())
        } else {
            Err(crate::wire::CodecError::InvalidJson)
        }
    })?;
    for f in def.fields {
        if let Some(value) = present(data, f.name)? {
            rule(&f.rule, value)?;
        }
    }
    Ok(())
}
fn rule(r: &Rule, data: &Value) -> Result<()> {
    match r.kind {
        schema::Kind::Object(child) => closed(child(), data),
        schema::Kind::List(item) => {
            for v in data.array()? {
                rule(item, v)?;
            }
            Ok(())
        }
        _ if !r.choices.is_empty() => {
            valid(data.with_text(|v| !v.starts_with("unknown_") && r.choices.contains(&v))?)
        }
        _ => Ok(()),
    }
}
pub(super) fn tags(s: Subject<'_>, v: &Value) -> Result<()> {
    let list = present(v, "tags")?
        .map(Value::array)
        .transpose()?
        .unwrap_or_default();
    unique(list, None, 64)?;
    for item in list {
        item.with_text(tag)??;
    }
    if let Some(Part::Array(items)) = s.get("tags") {
        if s.query("tags").is_none() {
            scope(list.len() == items.len())?;
        }
        for item in items {
            let item = item.text()?;
            scope(list.iter().any(|v| v.with_text(|x| x == item) == Ok(true)))?;
        }
    }
    Ok(())
}
pub(super) fn returned(s: Subject<'_>, v: &Value, key: &str) -> Result<()> {
    if let Some(value) = s.get(key) {
        echo(v.required(key)?, value)?;
    }
    Ok(())
}
pub(super) fn details(s: Subject<'_>, v: &Value) -> Result<()> {
    if let Some(d) = present(v, "description")? {
        d.with_text(description)??;
    }
    returned(s, v, "description")
}
pub(super) fn entity(s: Subject<'_>, v: &Value, kind: &str, key: &str) -> Result<()> {
    check_account(s.account(), v)?;
    for field in ["project_id", "organization_id", "id"] {
        v.required(field)?.with_text(id)??;
    }
    equal(v.required("region")?, locality(s)?.as_str())?;
    if let Some(srn) = present(v, "srn")? {
        srn.with_text(|text| {
            let srn = Srn::parse(text).map_err(|_| ContractError::Value)?;
            srn.verify_scope(
                s.destination.service(),
                s.destination.locality(),
                None,
                kind,
            )
            .map_err(|_| ContractError::Scope)?;
            equal(v.required("id")?, srn.resource_id())
        })??;
    }
    if let Some(expected) = s.path(key) {
        echo(v.required("id")?, expected)?;
    }
    dates(v)?;
    let name = v.required("name")?;
    name.with_text(label)??;
    if let Some(needle) = s.query("name") {
        let needle = needle.text()?;
        scope(name.with_text(|v| v.contains(needle))?)?;
    } else {
        returned(s, v, "name")?;
    }
    tags(s, v)?;
    details(s, v)
}

pub(super) fn interval(period: Duration, min: i64) -> Result<()> {
    valid(period >= Duration::new(min, 0)? && period <= Duration::new(31_536_000, 0)?)
}
