use super::*;

const VARS: &str = "environment_variables";

fn validate(k: &str, v: &str, total: &mut usize) -> Result<()> {
    bound(k.len(), 128)?;
    valid(
        k.as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
            && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
    )?;
    bound(v.len(), 32_768)?;
    valid(!v.contains('\0'))?;
    *total = total
        .checked_add(k.len())
        .and_then(|n| n.checked_add(v.len()))
        .ok_or(ContractError::Limit)?;
    bound(*total, 131_072)
}

pub(super) fn check(s: Subject<'_>, keys: Option<&[&str]>) -> Result<()> {
    let Some(Part::Map(values)) = s.get(VARS) else {
        return confirm(keys.is_none());
    };
    bound(values.len(), 128)?;
    let names = keys.ok_or(ContractError::Intent)?;
    confirm(values.len() == names.len())?;
    let mut total = 0;
    for ((k, v), expected) in values.iter().zip(names) {
        confirm(k == expected)?;
        validate(k, v.text()?, &mut total)?;
    }
    Ok(())
}

pub(super) fn returned(s: Subject<'_>, data: &Value, allow_inherited: bool) -> Result<()> {
    let Some(map) = response::present(data, VARS)? else {
        return scope(s.get(VARS).is_none());
    };
    let mut count = 0usize;
    let mut total = 0;
    output::visit(map, |key, value| {
        count = count.checked_add(1).ok_or(ContractError::Limit)?;
        bound(count, 128)?;
        value.with_text(|v| validate(key, v, &mut total))?
    })?;
    if let Some(Part::Map(values)) = s.get(VARS) {
        scope(allow_inherited || values.len() == count)?;
        for (key, value) in values {
            echo(map.required(key)?, value)?;
        }
    }
    Ok(())
}
