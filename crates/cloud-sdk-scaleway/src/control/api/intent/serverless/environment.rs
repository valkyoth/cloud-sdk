use super::*;

pub(super) fn key(value: &str) -> Result<()> {
    bound(value.len(), 128)?;
    valid(
        value
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_'),
    )
}

pub(super) fn value(v: &str) -> Result<()> {
    bound(v.len(), 32_768)?;
    valid(!v.contains('\0'))
}

fn count(total: &mut usize, k: &str, v: &str) -> Result<()> {
    key(k)?;
    value(v)?;
    *total = total
        .checked_add(k.len())
        .and_then(|b| b.checked_add(v.len()))
        .ok_or(ContractError::Limit)?;
    bound(*total, 131_072)
}

pub(super) fn plain(s: Subject<'_>, review: Option<&[&str]>) -> Result<()> {
    let Some(part) = s.get("environment_variables") else {
        return confirm(review.is_none());
    };
    let Part::Map(entries) = part else {
        return Err(ContractError::Value);
    };
    bound(entries.len(), 128)?;
    let names = review.ok_or(ContractError::Intent)?;
    confirm(names.len() == entries.len())?;
    let mut total = 0;
    for ((k, v), reviewed) in entries.iter().zip(names) {
        count(&mut total, k, v.text()?)?;
        confirm(k == reviewed)?;
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, review: Environment<'_>, create: bool) -> Result<()> {
    plain(s, review.plain)?;
    if let Some(Part::Map(entries)) = s.get("secret_environment_variables") {
        bound(entries.len(), 128)?;
        if entries.is_empty() {
            return confirm(!create && matches!(review.secrets, [SecretEdit::ClearMap]));
        }
        confirm(entries.len() == review.secrets.len())?;
        let mut total = 0;
        for ((key, part), edit) in entries.iter().zip(review.secrets) {
            confirm(matches!(edit,SecretEdit::Set(name) if name==key))?;
            if review.plain.is_some_and(|names| names.contains(key)) {
                return Err(ContractError::Duplicate);
            }
            let value = part.text()?;
            valid(!value.is_empty())?;
            count(&mut total, key, value)?;
        }
        return Ok(());
    }
    if s.get("secret_environment_variables").is_none() {
        return confirm(review.secrets.is_empty());
    }
    let entries = array(s, "secret_environment_variables")?;
    bound(entries.len(), 128)?;
    if entries.is_empty() {
        return Err(ContractError::Combination);
    }
    confirm(entries.len() == review.secrets.len())?;
    let mut total = 0;
    for (i, (part, edit)) in entries.iter().zip(review.secrets).enumerate() {
        let row = object(s, part)?;
        let name = required(row, "key")?;
        key(name)?;
        if review.plain.is_some_and(|names| names.contains(&name))
            || review.secrets.iter().take(i).any(|e| match e {
                SecretEdit::Set(k) | SecretEdit::Remove(k) => *k == name,
                SecretEdit::ClearMap => false,
            })
        {
            return Err(ContractError::Duplicate);
        }
        match edit {
            SecretEdit::ClearMap => return Err(ContractError::Intent),
            SecretEdit::Set(expected) => {
                confirm(name == *expected)?;
                let v = required(row, "value")?;
                valid(!v.is_empty())?;
                count(&mut total, name, v)?;
            }
            SecretEdit::Remove(expected) => {
                confirm(!create && name == *expected && row.get("value").is_none())?
            }
        }
    }
    Ok(())
}

pub(super) fn returned_plain(s: Subject<'_>, data: &Value) -> Result<()> {
    let Some(map) = result::present(data, "environment_variables")? else {
        return scope(s.get("environment_variables").is_none());
    };
    let mut size = 0usize;
    let mut total = 0;
    output::visit(map, |k, v| {
        size = size.checked_add(1).ok_or(ContractError::Limit)?;
        bound(size, 128)?;
        v.with_text(|v| count(&mut total, k, v))?
    })?;
    if let Some(Part::Map(expected)) = s.get("environment_variables") {
        scope(expected.len() == size)?;
        for (k, v) in expected {
            echo(map.required(k)?, v)?;
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, data: &Value) -> Result<()> {
    returned_plain(s, data)?;
    let supplied = s.get("secret_environment_variables").is_some();
    let Some(observed) = result::present(data, "secret_environment_variables")? else {
        return scope(!supplied);
    };
    if observed.kind() == Json::Object {
        return map_result(s, data, observed);
    }
    let rows = observed.array()?;
    bound(rows.len(), 128)?;
    let plain = result::present(data, "environment_variables")?;
    for (i, row) in rows.iter().enumerate() {
        let name = row.required("key")?;
        name.with_text(key)??;
        if let Some(map) = plain {
            scope(name.with_text(|k| map.get(k).map(|v| v.is_none()))??)?;
        }
        if row.get("value")?.is_some() {
            return Err(ContractError::Value);
        }
        row.required("hashed_value")?
            .with_text(|v| text(v, 4096))??;
        for previous in rows.iter().take(i) {
            if result::same(name, previous.required("key")?)? {
                return Err(ContractError::Duplicate);
            }
        }
    }
    if supplied {
        for entry in array(s, "secret_environment_variables")? {
            let item = object(s, entry)?;
            let k = required(item, "key")?;
            let mut found = false;
            for row in rows {
                found |= row.required("key")?.with_text(|v| v == k)?;
            }
            scope(found == item.get("value").is_some())?;
        }
    }
    Ok(())
}

fn map_result(s: Subject<'_>, data: &Value, map: &Value) -> Result<()> {
    let mut size = 0usize;
    let mut total = 0;
    let plain = result::present(data, "environment_variables")?;
    output::visit(map, |key, v| {
        if let Some(plain) = plain {
            scope(plain.get(key)?.is_none())?;
        }
        size = size.checked_add(1).ok_or(ContractError::Limit)?;
        bound(size, 128)?;
        v.with_text(|v| count(&mut total, key, v))?
    })?;
    if let Some(Part::Map(requested)) = s.get("secret_environment_variables") {
        scope(requested.len() == size)?;
        for (key, _) in requested {
            map.required(key)?;
        }
    }
    Ok(())
}
