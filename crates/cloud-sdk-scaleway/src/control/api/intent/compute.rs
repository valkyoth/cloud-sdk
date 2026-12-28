//! Product constraints beyond generated shape, media, effect and filter checks.

use super::*;
use crate::identity::{ResourceId, Srn};
use crate::wire::json::Kind as Json;

mod alpha;
mod approval;
mod body;
mod current;
mod filters;
mod legacy;
mod network;
mod resources;
mod scaling;
mod v1;

pub use approval::{ComputeEffect, ComputeIntent, ServerPower};
use body::BodyFields;

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    if spec.service.as_str() == "autoscaling" && spec.version == ApiVersion::V1Alpha2 {
        filters::validate(s, spec, action(spec)?)?;
        return scaling::request(s, spec, intent);
    }
    if spec.service.as_str() != "instance" {
        return Err(ContractError::Route);
    }
    let action = action(spec)?;
    filters::validate(s, spec, action)?;
    match (spec.version, spec.method) {
        (ApiVersion::V1, Method::Get) => v1::scope(s, action),
        (ApiVersion::V1, Method::Patch) if action == "SetServerUserData" => {
            project(s)?;
            approval::review(s, spec, intent)?.require(ComputeEffect::Replace)
        }
        (ApiVersion::V1, _) => legacy::request(s, action, approval::review(s, spec, intent)?),
        (ApiVersion::V2Alpha1, Method::Get) => alpha::scope(s, action),
        (ApiVersion::V2Alpha1, _) => {
            current::request(s, action, approval::review(s, spec, intent)?)
        }
        _ => Err(ContractError::Route),
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    if spec.service.as_str() == "autoscaling" && spec.version == ApiVersion::V1Alpha2 {
        return scaling::response(s, action(spec)?, data);
    }
    if spec.service.as_str() != "instance" {
        return Err(ContractError::Route);
    }
    let action = action(spec)?;
    match (spec.version, spec.method) {
        (ApiVersion::V1, Method::Get) => v1::read(s, action, data),
        (ApiVersion::V1, _) => legacy::response(s, action, data),
        (ApiVersion::V2Alpha1, Method::Get) => alpha::read(s, action, data),
        (ApiVersion::V2Alpha1, _) => current::response(s, action, data),
        _ => Err(ContractError::Route),
    }
}

fn action(spec: &Spec) -> Result<&'static str> {
    spec.key.rsplit('/').next().ok_or(ContractError::Route)
}

fn project(s: Subject<'_>) -> Result<&str> {
    s.account()
        .project()
        .map(ProjectId::as_str)
        .ok_or(ContractError::Scope)
}

fn organization(s: Subject<'_>) -> Result<&str> {
    s.account()
        .organization()
        .map(|org| org.as_str())
        .ok_or(ContractError::Scope)
}

fn id(value: &str) -> Result<()> {
    ResourceId::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn name(value: &str) -> Result<()> {
    if value.trim().is_empty() || value.contains(char::is_control) || value.len() > 1024 {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn key(value: &str) -> Result<()> {
    name(value)?;
    if matches!(value, "." | "..") || value.contains(['/', '\\', '?', '#', '%']) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn optional<'a>(item: &'a Value, field: &str) -> Result<Option<&'a Value>> {
    Ok(item.get(field)?.filter(|node| node.kind() != Json::Null))
}

fn check_text(item: &Value, fields: &[&str], test: fn(&str) -> Result<()>) -> Result<()> {
    for field in fields {
        if let Some(node) = optional(item, field)? {
            node.with_text(test)??;
        }
    }
    Ok(())
}

fn check_array(item: &Value, field: &str, test: impl Fn(&Value) -> Result<()>) -> Result<()> {
    if let Some(values) = optional(item, field)? {
        for node in values.array()? {
            test(node)?;
        }
    }
    Ok(())
}

fn matches_path(s: Subject<'_>, item: &Value, field: &str, path: &str) -> Result<()> {
    echo(
        item.required(field)?,
        s.path(path).ok_or(ContractError::Scope)?,
    )
}

fn matches_filter(s: Subject<'_>, v: &Value, field: &str) -> Result<()> {
    let Some(filter) = s.query(field) else {
        return Ok(());
    };
    let found = match filter {
        Part::Text(text) => v.with_text(|x| x == *text)?,
        Part::Array(ids) => ids.iter().any(|entry| echo(v, entry).is_ok()),
        _ => false,
    };
    if found {
        Ok(())
    } else {
        Err(ContractError::Scope)
    }
}
