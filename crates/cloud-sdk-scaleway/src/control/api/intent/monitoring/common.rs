use super::*;

pub(super) fn same(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(ContractError::Scope)
}

pub(super) fn valid(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(ContractError::Value)
}

pub(super) fn consent(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(ContractError::Intent)
}

pub(super) fn bound(n: usize, max: usize) -> Result<()> {
    (n <= max).then_some(()).ok_or(ContractError::Limit)
}

pub(super) fn uuid(v: &str) -> Result<()> {
    valid(ResourceId::new(v).is_ok())
}

pub(super) fn label(v: &str, max: usize) -> Result<()> {
    bound(v.len(), max)?;
    valid(!v.trim().is_empty() && !v.contains(char::is_control))
}

pub(super) fn text<'a>(s: Subject<'a>, key: &str) -> Result<Option<&'a str>> {
    s.get(key).map(Part::text).transpose()
}

pub(super) fn required<'a>(s: Subject<'a>, key: &str) -> Result<&'a str> {
    text(s, key)?.ok_or(ContractError::Missing)
}

pub(super) fn number(s: Subject<'_>, key: &str) -> Result<Option<u64>> {
    s.get(key)
        .map(|p| u64::try_from(p.integer()?).map_err(|_| ContractError::Value))
        .transpose()
}

pub(super) fn bind(s: Subject<'_>, key: &str, v: &str) -> Result<()> {
    same(required(s, key)? == v)
}

pub(super) fn flag(s: Subject<'_>, key: &str) -> Result<bool> {
    let Some(Part::Bool(b)) = s.get(key) else {
        return Err(ContractError::Missing);
    };
    Ok(*b)
}

pub(super) fn nested<'a>(s: Subject<'a>, v: &'a Part<'a>) -> Result<Subject<'a>> {
    let Part::Object(fields) = v else {
        return Err(ContractError::Value);
    };
    valid(!fields.iter().any(|f| matches!(f.part, Part::Null)))?;
    Ok(Subject { fields, ..s })
}

pub(super) fn object<'a>(s: Subject<'a>, key: &str) -> Result<Subject<'a>> {
    nested(s, s.get(key).ok_or(ContractError::Missing)?)
}

pub(super) fn items<'a>(s: Subject<'a>, key: &str) -> Result<&'a [Part<'a>]> {
    let Some(Part::Array(seq)) = s.get(key) else {
        return Err(ContractError::Missing);
    };
    Ok(seq)
}

pub(super) fn text_array(seq: &[Part<'_>], max: usize, length: usize) -> Result<()> {
    bound(seq.len(), max)?;
    for (i, p) in seq.iter().enumerate() {
        let name = p.text()?;
        label(name, length)?;
        if seq.iter().take(i).any(|p| p.text() == Ok(name)) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

pub(super) fn selection(seq: &[Part<'_>], expected: &[&str]) -> Result<()> {
    same(seq.len() == expected.len())?;
    for wanted in expected {
        same(seq.iter().any(|e| e.text() == Ok(*wanted)))?;
    }
    for p in seq {
        same(expected.contains(&p.text()?))?;
    }
    Ok(())
}

pub(super) fn project(s: Subject<'_>) -> Result<&str> {
    Ok(s.account().project().ok_or(ContractError::Scope)?.as_str())
}

pub(super) fn region(s: Subject<'_>) -> Result<Region> {
    match s.destination.locality() {
        Locality::Regional(region) => Ok(region),
        _ => Err(ContractError::Scope),
    }
}

pub(super) fn optional<'a>(v: &'a Value, k: &str) -> Result<Option<&'a Value>> {
    Ok(v.get(k)?.filter(|v| v.kind() != Kind::Null))
}

pub(super) fn get_num(v: &Value, k: &str) -> Result<u64> {
    validation::unsigned(v.required(k)?)
}

pub(super) fn observed(v: Presence<Observed<'_>>, wanted: &str) -> Result<()> {
    same(v.required()?.inspect(|v| v == wanted)?)
}

pub(super) fn check_text(v: &Value, k: &str, max: usize) -> Result<()> {
    v.required(k)?.with_text(|v| label(v, max))?
}

pub(super) fn echo_input(s: Subject<'_>, v: &Value, k: &str) -> Result<()> {
    if let Some(input) = s.get(k) {
        echo(v.required(k)?, input)?;
    }
    Ok(())
}

pub(super) fn scope(s: Subject<'_>, v: &Value) -> Result<()> {
    check_account(s.account(), v)?;
    if let Some(org) = v.get("organization_id")? {
        org.with_text(uuid)??;
    }
    if let Some(reg) = v.get("region")? {
        equal(reg, region(s)?.as_str())?;
    }
    if let (Some(expected), Some(actual)) = (s.get("deployment_id"), v.get("deployment_id")?) {
        echo(actual, expected)?;
    }
    let Approval::Monitoring(review) = s.intent.approval else {
        return Err(ContractError::Intent);
    };
    if review.operation != r::CreateToken::ID {
        valid(optional(v, "secret_key")?.is_none())?;
    }
    if !matches!(
        review.operation,
        g::CreateGrafanaUser::ID | g::ResetGrafanaUserPassword::ID
    ) {
        valid(optional(v, "password")?.is_none())?;
    }
    for k in [
        "private_key",
        "access_token",
        "token",
        "api_key",
        "secret",
        "credentials",
    ] {
        valid(optional(v, k)?.is_none())?;
    }
    let time = |k| -> Result<Option<Timestamp>> {
        optional(v, k)?
            .map(|t| Ok(t.with_text(Timestamp::parse)??))
            .transpose()
    };
    if let (Some(a), Some(b)) = (time("created_at")?, time("updated_at")?) {
        valid(a <= b)?;
    }
    Ok(())
}

pub(super) fn regional(s: Subject<'_>, v: &Value) -> Result<()> {
    scope(s, v)?;
    v.required("region")?;
    Ok(())
}

pub(super) fn srn(
    s: Subject<'_>,
    v: &Value,
    kind: &str,
    id: &Value,
    parent: Option<(&str, &str)>,
) -> Result<()> {
    if let Some(name) = v.get("srn")? {
        name.with_text(|name| {
            let srn = Srn::parse(name).map_err(|_| ContractError::Value)?;
            srn.verify_scope(
                s.destination.service(),
                s.destination.locality(),
                parent,
                kind,
            )
            .map_err(|_| ContractError::Scope)?;
            equal(id, srn.resource_id())
        })??;
    }
    Ok(())
}

pub(super) fn identity(s: Subject<'_>, v: &Value, path: &str) -> Result<()> {
    let id = v.required("id")?;
    id.with_text(|x| {
        uuid(x)?;
        same(x != project(s)?)
    })??;
    if let Some(expected) = s.path(path) {
        echo(id, expected)?;
    }
    Ok(())
}

pub(super) fn each(
    v: &Value,
    k: &str,
    key: &str,
    max: usize,
    mut check: impl FnMut(&Value) -> Result<()>,
) -> Result<()> {
    let seq = v.required(k)?.array()?;
    bound(seq.len(), max)?;
    for (i, item) in seq.iter().enumerate() {
        check(item)?;
        let value = if key.is_empty() {
            item
        } else {
            item.required(key)?
        };
        value.with_text(|x| {
            for prev in seq.iter().take(i) {
                let earlier = if key.is_empty() {
                    prev
                } else {
                    prev.required(key)?
                };
                if equal(earlier, x).is_ok() {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        })??;
    }
    Ok(())
}

pub(super) fn strings(v: &Value, k: &str, max: usize, length: usize) -> Result<()> {
    each(v, k, "", max, |e| e.with_text(|x| label(x, length))?)
}

pub(super) fn equals(v: &Value, k: &str, values: &[&str]) -> Result<()> {
    let seq = v.required(k)?.array()?;
    same(seq.len() == values.len())?;
    for value in seq {
        same(value.with_text(|x| values.contains(&x))?)?;
    }
    Ok(())
}
