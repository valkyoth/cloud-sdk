use super::*;
use crate::{credentials::MAX_SECRET_KEY_BYTES, wire::json::Kind};
use cloud_sdk::authentication::MAX_SIGNING_KEY_ID_BYTES;

fn scoped(s: Subject<'_>, item: &Value) -> Result<()> {
    let project = s.account().project().ok_or(ContractError::Scope)?;
    equal(item.required("project_id")?, project.as_str())?;
    equal(item.required("region")?, region(s)?.as_str())
}

fn unique(previous: &[Value], item: &Value, key: &str) -> Result<()> {
    item.required(key)?.with_text(|current| {
        for other in previous {
            if other.required(key)?.with_text(|v| current == v)? {
                return Err(ContractError::Duplicate);
            }
        }
        Ok(())
    })?
}

pub(super) fn protocols(s: Subject<'_>, data: &Value) -> Result<()> {
    let protocols = data.required("protocols")?.array()?;
    if protocols.len() > 16 {
        return Err(ContractError::Limit);
    }
    for (i, p) in protocols.iter().enumerate() {
        scoped(s, p)?;
        unique(protocols.get(..i).ok_or(ContractError::Limit)?, p, "type")?;
        for key in ["credentials", "resources"] {
            if let Some(value) = p.get(key)?
                && value.kind() != Kind::Null
                && validation::signed(value)? < 0
            {
                return Err(ContractError::Value);
            }
        }
    }
    Ok(())
}

pub(super) fn info(
    s: Subject<'_>,
    data: &Value,
    protocol: MessagingProtocol,
    action: Action,
) -> Result<()> {
    scoped(s, data)?;
    let status = data.required("status")?;
    match action {
        Action::Activate => equal(status, "enabled")?,
        Action::Deactivate => equal(status, "disabled")?,
        _ => (),
    }
    let project = s.account().project().ok_or(ContractError::Scope)?;
    let destination = protocol.destination(project, region(s)?)?;
    let (own, other) = match protocol {
        MessagingProtocol::Sqs => ("sqs_endpoint_url", "sns_endpoint_url"),
        MessagingProtocol::Sns => ("sns_endpoint_url", "sqs_endpoint_url"),
    };
    if data.get(other)?.is_some() {
        return Err(ContractError::Scope);
    }
    let enabled = status.with_text(|v| v == "enabled")?;
    match data.get(own)? {
        None if !enabled => Ok(()),
        None => Err(ContractError::Missing),
        Some(url) => {
            if url.with_text(|v| {
                (!enabled && v.is_empty())
                    || v.strip_prefix("https://").is_some_and(|host| {
                        host.strip_suffix('/').unwrap_or(host) == destination.identity().host()
                    })
            })? {
                Ok(())
            } else {
                Err(ContractError::Scope)
            }
        }
    }
}

fn flags(value: &Value) -> Result<MessagingPermissions> {
    Ok(MessagingPermissions {
        can_publish: value.required("can_publish")?.boolean()?,
        can_manage: value.required("can_manage")?.boolean()?,
        can_receive: value.required("can_receive")?.boolean()?,
    })
}

pub(super) fn credential(
    s: Subject<'_>,
    item: &Value,
    protocol: MessagingProtocol,
    action: Action,
) -> Result<()> {
    scoped(s, item)?;
    let identifier = item.required("id")?;
    identifier.with_text(id)??;
    if let Some(path) = s.path(protocol.key()) {
        echo(identifier, path)?;
    }
    if let Some(name) = s.get("name") {
        echo(item.required("name")?, name)?;
    }
    let permissions = flags(item.required("permissions")?)?;
    if matches!(action, Action::Create | Action::Update) {
        let Approval::Messaging(
            _,
            _,
            _,
            MessagingReview::Issue(bits)
            | MessagingReview::Change {
                permissions: bits, ..
            },
        ) = s.intent.approval
        else {
            return Err(ContractError::Intent);
        };
        if permissions != bits {
            return Err(ContractError::Intent);
        }
    }
    if !item.required("access_key")?.with_text(|key| {
        !key.is_empty()
            && key.len() <= MAX_SIGNING_KEY_ID_BYTES
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
    })? {
        return Err(ContractError::Value);
    }
    // The creation response is the only one-time material handoff. Some
    // serializers emit an empty string on reads; it conveys no secret.
    if action == Action::Create {
        if !item.required("secret_key")?.with_text(|secret| {
            !secret.is_empty()
                && secret.len() <= MAX_SECRET_KEY_BYTES
                && secret.as_bytes().iter().all(u8::is_ascii_graphic)
        })? {
            return Err(ContractError::Value);
        }
    } else if let Some(secret) = item.get("secret_key")?
        && !secret.with_text(str::is_empty)?
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn list(s: Subject<'_>, data: &Value, protocol: MessagingProtocol) -> Result<()> {
    let rows = data.required(protocol.rows())?.array()?;
    if rows.len() > 100 {
        return Err(ContractError::Limit);
    }
    for (i, item) in rows.iter().enumerate() {
        credential(s, item, protocol, Action::List)?;
        unique(rows.get(..i).ok_or(ContractError::Limit)?, item, "id")?;
    }
    Ok(())
}
