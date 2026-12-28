//! IAM v1alpha1 identity intent, independently of exact-wire permit review.

use super::*;
use crate::identity::{OrganizationId, ResourceId};

mod change;
mod result;
mod ssh;

pub use change::{IamChange, IamPrincipal};
pub use ssh::{SshAlgorithm, SshPublicKey};

impl<'a> Intent<'a> {
    /// Confirm one independently reviewed IAM identity change in this organization.
    ///
    /// Check current IAM permissions, resource ownership, managed/protected status
    /// and a recovery path first. This cannot replace the exact-request permit.
    pub const fn iam_change(mut self, org: OrganizationId<'a>, change: IamChange<'a>) -> Self {
        self.approval = Approval::Iam(org, change);
        self
    }
}

pub(super) fn action(spec: &Spec) -> Result<&'static str> {
    spec.key
        .strip_prefix("iam/v1alpha1/Api/")
        .ok_or(ContractError::Route)
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let op = action(spec)?;
    let org = s.account().organization().ok_or(ContractError::Scope)?;
    let project = s.account().project();
    let ssh = op.ends_with("SSHKey") || op == "ListSSHKeys";
    if !ssh && project.is_some() {
        return Err(ContractError::Scope);
    }
    if op.starts_with("List") {
        // Never omit an applicable filter and rely on the token's defaults.
        if ssh && project.is_some() {
            required(s, "project_id")?;
        } else {
            required(s, "organization_id")?;
        }
    }
    fields(s, spec, if ssh { 1_000 } else { 64 })?;
    for name in [
        "user_id",
        "group_id",
        "application_id",
        "target_user_id",
        "ssh_key_id",
    ] {
        if let Some(value) = s.get(name) {
            id(value.text()?)?;
        }
    }
    for name in ["user_ids", "application_ids", "group_ids"] {
        if let Some(Part::Array(items)) = s.get(name) {
            unique(items, 1_000, id)?;
        }
    }
    if spec.method == Method::Get {
        return match op {
            "GetUser" | "GetUserConnections" | "GetGroup" | "GetApplication" | "GetSSHKey"
            | "ListUsers" | "ListGroups" | "ListApplications" | "ListSSHKeys" => Ok(()),
            _ => Err(ContractError::Route),
        };
    }
    let Approval::Iam(reviewed, change) = intent.approval else {
        return Err(ContractError::Intent);
    };
    if reviewed != org {
        return Err(ContractError::Scope);
    }
    change::check(s, op, change)
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    result::check(s, action(spec)?, data)
}

pub(super) fn required<'a>(s: Subject<'a>, name: &str) -> Result<&'a str> {
    s.get(name).ok_or(ContractError::Missing)?.text()
}

pub(super) fn id(value: &str) -> Result<()> {
    ResourceId::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

pub(super) fn label(value: &str, max: usize) -> Result<()> {
    if value.trim().is_empty() || value.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    if value.chars().count() > max {
        return Err(ContractError::Limit);
    }
    Ok(())
}

pub(super) fn unique(
    items: &[Part<'_>],
    bound: usize,
    check: fn(&str) -> Result<()>,
) -> Result<()> {
    if items.len() > bound {
        return Err(ContractError::Limit);
    }
    let mut seen = alloc::vec::Vec::new();
    seen.try_reserve_exact(items.len())
        .map_err(|_| ContractError::Allocation)?;
    for item in items {
        let value = item.text()?;
        check(value)?;
        seen.push(value);
    }
    seen.sort_unstable();
    if seen.windows(2).any(|pair| pair.first() == pair.last()) {
        return Err(ContractError::Duplicate);
    }
    Ok(())
}

pub(super) fn fields(s: Subject<'_>, spec: &Spec, max_name: usize) -> Result<()> {
    if spec.method == Method::Patch && !s.fields.iter().any(|f| f.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    for field in s.fields {
        match (field.field.name, &field.part) {
            ("name", Part::Text(value)) => label(value, max_name)?,
            ("description", Part::Text(value)) if !value.is_empty() => label(value, 200)?,
            ("tags", Part::Array(values)) => unique(values, 10, tag)?,
            ("tag", Part::Text(value)) => tag(value)?,
            (_, Part::Null) => return Err(ContractError::Value),
            _ => {}
        }
    }
    Ok(())
}

fn tag(value: &str) -> Result<()> {
    label(value, 255)?;
    if !value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"._-/=+@ ".contains(&b))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}
