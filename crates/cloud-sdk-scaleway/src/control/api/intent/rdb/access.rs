//! Permissions, mutable settings and network access have separate consequences.
use super::changes::{bind_path, consent, retention};
use super::*;
use core::net::IpAddr;

pub(super) fn identifier(name: &str) -> Result<()> {
    label(name)?;
    if name.trim() != name
        || matches!(name, "." | "..")
        || name.contains(['*', '/', '\\', '?', '#', '%'])
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn password(value: &str) -> Result<()> {
    // At most 128 four-byte code points. Never format or clone the input.
    limit(value.len(), 512)?;
    let mut lower = false;
    let mut upper = false;
    let mut digit = false;
    let mut special = false;
    for c in value.chars() {
        if c.is_control() {
            return Err(ContractError::Value);
        }
        lower |= c.is_lowercase();
        upper |= c.is_uppercase();
        digit |= c.is_ascii_digit();
        special |= c.is_ascii_punctuation();
    }
    if !(lower && upper && digit && special && (8..=128).contains(&value.chars().count())) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn user(s: Subject<'_>, fields: Fields<'_>, op: &str, r: &RdbReview<'_>) -> Result<RdbChange> {
    let desired = fields.boolean("is_admin")?;
    if let Some(value) = fields.optional("password")? {
        password(value)?;
    }
    if op == "CreateUser" {
        identifier(fields.text("name")?)?;
        fields.need("password")?;
        if desired == Some(false) {
            return Ok(RdbChange::Credentials);
        }
        desired.ok_or(ContractError::Missing)?;
    } else {
        let RdbEvidence::User {
            instance,
            name,
            admin,
            other_admin,
        } = r.evidence
        else {
            return Err(ContractError::Intent);
        };
        identifier(name)?;
        bind_path(s, "instance_id", instance.as_str())?;
        bind_path(s, "name", name)?;
        if op == "UpdateUser" && desired.is_none() {
            fields.need("password")?;
            return Ok(RdbChange::Credentials);
        }
        if admin && desired != Some(true) {
            consent(other_admin)?;
        }
    }
    consent(r.privileges)?;
    Ok(if desired == Some(true) {
        RdbChange::Grant
    } else {
        RdbChange::Revoke
    })
}

pub(super) fn settings(items: &[Part<'_>], mutable: Option<&[&str]>) -> Result<()> {
    if mutable.is_some() && items.is_empty() {
        return Err(ContractError::Missing);
    }
    for (i, item) in items.iter().enumerate() {
        let setting = Fields::object(item)?;
        let name = setting.text("name")?;
        label(name)?;
        if let Some(allowed) = mutable {
            consent(allowed.contains(&name))?;
        }
        let value = setting.text("value")?;
        limit(value.len(), 4096)?;
        if value.contains(char::is_control) {
            return Err(ContractError::Value);
        }
        for old in prior(items, i)? {
            if Fields::object(old)?.text("name")? == name {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

fn modify_settings(
    s: Subject<'_>,
    fields: Fields<'_>,
    op: &str,
    r: &RdbReview<'_>,
) -> Result<RdbChange> {
    let RdbEvidence::Settings(instance, allowed) = r.evidence else {
        return Err(ContractError::Intent);
    };
    bind_path(s, "instance_id", instance.as_str())?;
    limit(allowed.len(), 256)?;
    for item in allowed {
        label(item)?;
    }
    // A non-hot change can require a restart.
    consent(r.interruption)?;
    if op == "DeleteInstanceSettings" {
        let names = fields.list("setting_names")?;
        if names.is_empty() {
            return Err(ContractError::Missing);
        }
        unique_text(names, label)?;
        for name in names {
            consent(allowed.contains(&name.text()?))?;
        }
        return Ok(RdbChange::Remove);
    }
    settings(fields.list("settings")?, Some(allowed))?;
    Ok(if op == "AddInstanceSettings" {
        RdbChange::Append
    } else {
        RdbChange::Replace
    })
}

fn cidr(value: &str) -> Result<(IpAddr, u32)> {
    let (address, prefix) = catalog::network(value)?;
    let aligned = match address {
        IpAddr::V4(ip) => u32::from(ip).trailing_zeros() >= 32_u32.saturating_sub(prefix),
        IpAddr::V6(ip) => u128::from(ip).trailing_zeros() >= 128_u32.saturating_sub(prefix),
    };
    if !aligned {
        return Err(ContractError::Value);
    }
    Ok((address, prefix))
}

fn acl(fields: Fields<'_>, op: &str, r: &RdbReview<'_>) -> Result<RdbChange> {
    consent(r.network)?;
    let remove = op == "DeleteInstanceACLRules";
    let items = fields.list(if remove { "acl_rule_ips" } else { "rules" })?;
    if items.is_empty() {
        return if op == "SetInstanceACLRules" {
            Ok(RdbChange::Clear)
        } else {
            Err(ContractError::Missing)
        };
    }
    let network = |item: &Part<'_>| {
        if remove {
            return cidr(item.text()?);
        }
        let rule = Fields::object(item)?;
        if let Some(description) = rule.optional("description")? {
            limit(description.len(), 4096)?;
            if description.contains(char::is_control) {
                return Err(ContractError::Value);
            }
        }
        cidr(rule.text("ip")?)
    };
    for (i, item) in items.iter().enumerate() {
        let current = network(item)?;
        if !remove && current.1 == 0 {
            consent(r.all_sources)?;
        }
        for old in prior(items, i)? {
            if network(old)? == current {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(match op {
        "AddInstanceACLRules" => RdbChange::Append,
        "SetInstanceACLRules" => RdbChange::Replace,
        "DeleteInstanceACLRules" => RdbChange::Remove,
        _ => return Err(ContractError::Route),
    })
}

pub(super) fn check(
    s: Subject<'_>,
    fields: Fields<'_>,
    op: &str,
    r: &RdbReview<'_>,
) -> Result<RdbChange> {
    match op {
        "CreateDatabase" => {
            identifier(fields.text("name")?)?;
            Ok(RdbChange::Provision)
        }
        "DeleteDatabase" => {
            let RdbEvidence::Database {
                instance,
                name,
                managed: false,
            } = r.evidence
            else {
                return Err(ContractError::Intent);
            };
            identifier(name)?;
            bind_path(s, "name", name)?;
            bind_path(s, "instance_id", instance.as_str())?;
            retention(r, None)?;
            Ok(RdbChange::Delete)
        }
        "CreateUser" | "UpdateUser" | "DeleteUser" => user(s, fields, op, r),
        "SetPrivilege" => {
            for field in ["database_name", "user_name"] {
                identifier(fields.text(field)?)?;
            }
            consent(r.privileges)?;
            match fields.text("permission")? {
                "none" => Ok(RdbChange::Revoke),
                "all" | "custom" | "readonly" | "readwrite" => Ok(RdbChange::Grant),
                _ => Err(ContractError::Value),
            }
        }
        "AddInstanceSettings" | "SetInstanceSettings" | "DeleteInstanceSettings" => {
            modify_settings(s, fields, op, r)
        }
        "AddInstanceACLRules" | "SetInstanceACLRules" | "DeleteInstanceACLRules" => {
            acl(fields, op, r)
        }
        _ => Err(ContractError::Route),
    }
}
