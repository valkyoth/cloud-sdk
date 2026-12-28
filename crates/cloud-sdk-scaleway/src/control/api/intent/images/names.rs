use super::*;
use crate::identity::ResourceName;

pub(super) fn uuid(text: &str) -> Result<()> {
    ResourceId::new(text)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

pub(super) fn key(value: &str) -> Result<()> {
    // SDK pointer fields distinguish a literal empty string from omission.
    if value.is_empty() {
        Ok(())
    } else {
        uuid(value)
    }
}

fn bounded(value: &str, limit: usize) -> Result<()> {
    if value.len() > limit {
        return Err(ContractError::Limit);
    }
    if value.is_empty() || value.trim() != value || value.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn tag(name: &str) -> Result<()> {
    bounded(name, 128)?;
    if name.starts_with(['.', '-'])
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn namespace(name: &str) -> Result<()> {
    bounded(name, 255)?;
    ResourceName::new(name).map_err(|_| ContractError::Value)?;
    if !name.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !name.ends_with(|c: char| c.is_ascii_alphanumeric())
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn image(name: &str) -> Result<()> {
    bounded(name, 255)?;
    for segment in name.split('/') {
        namespace(segment)?;
        let mut bytes = segment.bytes().peekable();
        while let Some(b) = bytes.next() {
            match b {
                b'-' => while bytes.next_if_eq(&b'-').is_some() {},
                b'_' => {
                    let _ = bytes.next_if_eq(&b'_');
                }
                b'.' => {}
                _ => continue,
            }
            if !bytes.peek().is_some_and(u8::is_ascii_alphanumeric) {
                return Err(ContractError::Value);
            }
        }
    }
    Ok(())
}

pub(super) fn physical_name(name: &str) -> Result<()> {
    bounded(name, 255)?;
    ResourceName::new(name).map_err(|_| ContractError::Value)?;
    Ok(())
}

pub(super) fn artifact_path(name: &str) -> Result<()> {
    bounded(name, 1024)?;
    // The full artifact name is output data. It cannot replace a path ID,
    // a registry host, or a separately selected transport destination.
    if name.contains(['?', '#', '\\']) || name.split('/').any(|s| matches!(s, "" | "." | "..")) {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn digest(value: &str) -> Result<()> {
    let (hex, width) = if let Some(hex) = value.strip_prefix("sha512:") {
        (hex, 128)
    } else {
        (value.strip_prefix("sha256:").unwrap_or(value), 64)
    };
    if hex.len() != width
        || !hex
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn endpoint(value: &Value, project: &Value, region: Region, name: &Value) -> Result<()> {
    value.with_text(|endpoint| {
        let (host, namespace) = endpoint.split_once('/').ok_or(ContractError::Value)?;
        equal(name, namespace)?;
        let namespace = ResourceName::new(namespace).map_err(|_| ContractError::Value)?;
        project.with_text(|id| {
            let project = ProjectId::new(id).map_err(|_| ContractError::Value)?;
            let expected = Destination::registry(project, region, namespace)
                .map_err(|_| ContractError::Value)?;
            if host != expected.identity().host() {
                return Err(ContractError::Scope);
            }
            Ok(())
        })?
    })?
}

pub(super) fn hostname(value: &str) -> Result<()> {
    bounded(value, 253)?;
    // No Artifact Registry distribution endpoint is admitted by this API.
    if !value.contains('.')
        || value.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
    {
        return Err(ContractError::Value);
    }
    Ok(())
}
