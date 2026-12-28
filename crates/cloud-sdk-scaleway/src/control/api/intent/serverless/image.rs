use super::*;
use crate::identity::ResourceName;

/// Registry references are deployment data; never parse them as credentials or fetch them.
pub(super) fn reference(s: Subject<'_>, value: &str) -> Result<()> {
    text(value, 512)?;
    let (registry, path) = value.split_once('/').ok_or(ContractError::Value)?;
    let (repository, selector) = if let Some((repo, digest)) = path.split_once("@sha256:") {
        valid(
            digest.len() == 64
                && digest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')),
        )?;
        (repo, digest)
    } else {
        let (repo, tag) = path.rsplit_once(':').ok_or(ContractError::Value)?;
        valid(
            !tag.starts_with(['.', '-'])
                && tag.len() <= 128
                && tag
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-')),
        )?;
        (repo, tag)
    };
    valid(!selector.is_empty() && repository.len() <= 255 && repository.contains('/'))?;
    for segment in repository.split('/') {
        valid(
            segment
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
                && segment
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && !segment.contains("..")
                && segment.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'.' | b'_')
                }),
        )?;
    }
    origin(
        s,
        registry,
        repository.split('/').next().ok_or(ContractError::Value)?,
    )
}

pub(super) fn origin(s: Subject<'_>, registry: &str, namespace: &str) -> Result<()> {
    let namespace = ResourceName::new(namespace).map_err(|_| ContractError::Value)?;
    let route = Destination::registry(
        s.account().project().ok_or(ContractError::Scope)?,
        locality(s)?,
        namespace,
    )
    .map_err(|_| ContractError::Value)?;
    scope(registry == route.identity().host())
}

pub(super) fn argv(s: Subject<'_>, field: &str) -> Result<()> {
    if s.get(field).is_none() {
        return Ok(());
    }
    let args = array(s, field)?;
    bound(args.len(), 128)?;
    let mut total = 0usize;
    for arg in args {
        let value = arg.text()?;
        text(value, 4096)?;
        total = total.checked_add(value.len()).ok_or(ContractError::Limit)?;
    }
    bound(total, 32_768)
}

pub(super) fn observed_args(s: Subject<'_>, data: &Value, key: &str) -> Result<()> {
    if let Some(args) = result::present(data, key)? {
        let rows = args.array()?;
        bound(rows.len(), 128)?;
        let mut total = 0usize;
        for item in rows {
            let size = item.with_text(|v| {
                text(v, 4096)?;
                Ok::<_, ContractError>(v.len())
            })??;
            total = total.checked_add(size).ok_or(ContractError::Limit)?;
        }
        bound(total, 32_768)?;
    }
    result::list_text(s, data, key)
}
