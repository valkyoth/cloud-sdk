use super::*;
use crate::wire::scalar::parse_u32;

const LIMIT: usize = 64;

fn version(value: &str) -> Result<()> {
    valid(parse_u32(value)? > 0)
}

fn path(value: &str) -> Result<()> {
    text(value, 512)?;
    let relative = value.strip_prefix('/').ok_or(ContractError::Value)?;
    valid(!matches!(
        relative.split('/').next(),
        Some("proc" | "sys" | "dev" | "etc" | "bin" | "sbin" | "usr" | "boot" | "lib" | "lib64")
    ))?;
    valid(relative.split('/').all(|segment| {
        !segment.is_empty()
            && !matches!(segment, "." | "..")
            && segment.len() <= 128
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    }))
}

fn binding(s: Subject<'_>, item: JobSecret<'_>, create: bool) -> Result<()> {
    if create {
        target(s, "secret_manager_id", item.manager)?;
    }
    version(item.version)?;
    if create || s.get("secret_manager_version").is_some() {
        confirm(required(s, "secret_manager_version")? == item.version)?;
    }
    let (key, value) = match item.mount {
        Mount::File(value) => {
            path(value)?;
            ("path", value)
        }
        Mount::Variable(value) => {
            environment::key(value)?;
            ("env_var_name", value)
        }
    };
    if create || s.get("path").is_some() || s.get("env_var_name").is_some() {
        choice(s, &["path", "env_var_name"])?;
        confirm(optional(s, key)? == Some(value))?;
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, op: &str, review: JobChange<'_>) -> Result<()> {
    match (op, review) {
        ("CreateSecrets" | "CreateJobDefinitionSecrets", JobChange::Attach(definition, items)) => {
            target(s, DEFINITION, definition)?;
            let entries = array(s, "secrets")?;
            bound(entries.len(), LIMIT)?;
            valid(!entries.is_empty())?;
            confirm(entries.len() == items.len())?;
            for (i, (part, item)) in entries.iter().zip(items).enumerate() {
                binding(object(s, part)?, *item, true)?;
                if items.iter().take(i).any(|p| p.mount == item.mount) {
                    return Err(ContractError::Duplicate);
                }
            }
        }
        (
            "UpdateSecret" | "UpdateJobDefinitionSecret",
            JobChange::UpdateSecret(definition, reference, item),
        ) => {
            if s.path(DEFINITION).is_some() {
                target(s, DEFINITION, definition)?;
            }
            target(s, "secret_id", reference)?;
            binding(s, item, false)?;
        }
        (
            "DeleteSecret" | "DeleteJobDefinitionSecret",
            JobChange::Detach(definition, reference),
        ) => {
            if s.path(DEFINITION).is_some() {
                target(s, DEFINITION, definition)?;
            }
            target(s, "secret_id", reference)?;
        }
        _ => return Err(ContractError::Intent),
    }
    Ok(())
}

// The API returns references only. Reject unexpected data even inside a mount object.
fn only(data: &Value, keys: &[&str]) -> Result<()> {
    output::visit(data, |k, _| valid(keys.contains(&k)))
}

fn destination(row: &Value) -> Result<(&str, &Value)> {
    hooks::choice_fields(row, "file", "env_var")?;
    if let Some(file) = result::present(row, "file")? {
        only(file, &["path"])?;
        let value = file.required("path")?;
        value.with_text(path)??;
        Ok(("file", value))
    } else {
        let var = row.required("env_var")?;
        only(var, &["name"])?;
        let value = var.required("name")?;
        value.with_text(environment::key)??;
        Ok(("env_var", value))
    }
}

fn reference(s: Subject<'_>, row: &Value, track: Track) -> Result<()> {
    only(
        row,
        &[
            "secret_id",
            "secret_manager_id",
            "secret_manager_version",
            "file",
            "env_var",
            "region",
            "srn",
            DEFINITION,
        ],
    )?;
    result::entity_key(s, row, "secret_id", "secrets", "secret_id")?;
    if track == Track::JobsAlpha2 || row.get(DEFINITION)?.is_some() {
        result::parent(s, row, DEFINITION)?;
    }
    row.required("secret_manager_id")?.with_text(id)??;
    row.required("secret_manager_version")?
        .with_text(version)??;
    destination(row)?;
    Ok(())
}

fn expected(row: &Value, item: JobSecret<'_>) -> Result<()> {
    equal(row.required("secret_manager_id")?, item.manager.as_str())?;
    equal(row.required("secret_manager_version")?, item.version)?;
    let (kind, value) = destination(row)?;
    let (expected, raw) = match item.mount {
        Mount::File(path) => ("file", path),
        Mount::Variable(key) => ("env_var", key),
    };
    scope(kind == expected)?;
    equal(value, raw)
}

fn batch(
    s: Subject<'_>,
    rows: &[Value],
    track: Track,
    items: Option<&[JobSecret<'_>]>,
) -> Result<()> {
    bound(rows.len(), LIMIT)?;
    if let Some(items) = items {
        scope(rows.len() == items.len())?;
    }
    for (i, row) in rows.iter().enumerate() {
        reference(s, row, track)?;
        let (kind, value) = destination(row)?;
        for prior in rows.iter().take(i) {
            let (other, previous) = destination(prior)?;
            if result::same(prior.required("secret_id")?, row.required("secret_id")?)?
                || kind == other && result::same(value, previous)?
            {
                return Err(ContractError::Duplicate);
            }
        }
        // Response order is not authority: match unique mounts, then verify the source.
        if let Some(items) = items {
            let item = value
                .with_text(|v| {
                    items.iter().find(|item| match item.mount {
                        Mount::File(path) => kind == "file" && path == v,
                        Mount::Variable(key) => kind == "env_var" && key == v,
                    })
                })?
                .ok_or(ContractError::Scope)?;
            expected(row, *item)?;
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value, track: Track) -> Result<()> {
    match op {
        "ListSecrets" | "ListJobDefinitionSecrets" => {
            only(data, &["total_count", "secrets"])?;
            batch(
                s,
                result::collection(data, "secrets", LIMIT, true)?,
                track,
                None,
            )
        }
        "CreateSecrets" | "CreateJobDefinitionSecrets" => {
            only(data, &["secrets"])?;
            let JobChange::Attach(_, items) = decision(s, track)? else {
                return Err(ContractError::Intent);
            };
            batch(s, data.required("secrets")?.array()?, track, Some(items))
        }
        "GetSecret" | "GetJobDefinitionSecret" => reference(s, data, track),
        "UpdateSecret" | "UpdateJobDefinitionSecret" => {
            reference(s, data, track)?;
            let JobChange::UpdateSecret(definition, _, item) = decision(s, track)? else {
                return Err(ContractError::Intent);
            };
            if track == Track::JobsAlpha2 {
                equal(data.required(DEFINITION)?, definition.as_str())?;
            }
            expected(data, item)
        }
        _ => Err(ContractError::Route),
    }
}
