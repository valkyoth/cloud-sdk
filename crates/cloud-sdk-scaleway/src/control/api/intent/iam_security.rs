//! Additional IAM v1alpha1 rules for security, access and trust configuration.

use super::iam::{action, fields, id, label, required, unique};
use super::*;
use crate::identity::{OrganizationId, ResourceId};
use crate::wire::{
    json::Kind as Json,
    scalar::{Duration, Timestamp},
};

mod approval;
mod federation;
mod inventory;
mod keys;
mod organization;
mod policy;
mod rules;

pub use approval::{IamSecurity, KeyLifetime, LoginMethod, PolicyPrincipal, PolicyRule, RuleScope};

enum Family {
    Unknown,
    Policy,
    Keys,
    Inventory,
    Organization,
    Federation,
}

fn family(op: &str) -> Family {
    match op {
        "ListPolicies" | "GetPolicy" | "CreatePolicy" | "UpdatePolicy" | "DeletePolicy"
        | "ClonePolicy" | "SetRules" | "ListRules" | "CheckPermissions" => Family::Policy,
        "CreateAPIKey" | "GetAPIKey" | "ListAPIKeys" | "UpdateAPIKey" | "DeleteAPIKey"
        | "DeleteJWT" | "GetJWT" | "ListJWTs" => Family::Keys,
        "GetLog" | "ListLogs" | "ListQuota" | "GetQuotum" | "ListPermissionSets"
        | "ListGracePeriods" => Family::Inventory,
        "GetOrganization"
        | "SetOrganizationAlias"
        | "UpdateOrganizationLoginMethods"
        | "GetOrganizationSecuritySettings"
        | "UpdateOrganizationSecuritySettings" => Family::Organization,
        "AddSamlCertificate"
        | "DeleteSamlCertificate"
        | "GetSamlCertificate"
        | "ListSamlCertificates"
        | "DeleteSaml"
        | "EnableOrganizationSaml"
        | "GetOrganizationSaml"
        | "UpdateSaml"
        | "ParseSamlMetadata"
        | "CreateScimToken"
        | "DeleteScim"
        | "DeleteScimToken"
        | "EnableOrganizationScim"
        | "GetOrganizationScim"
        | "GetScimToken"
        | "ListScimTokens" => Family::Federation,
        _ => Family::Unknown,
    }
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let op = action(spec)?;
    let family = family(op);
    let org = s.account().organization().ok_or(ContractError::Scope)?;
    if s.account().project().is_some() && op != "CheckPermissions" {
        return Err(ContractError::Scope);
    }
    fields(s, spec, 64)?;
    for pair in s.fields {
        let name = pair.field.name;
        if matches!(
            name,
            "application_id"
                | "audience_id"
                | "bearer_id"
                | "certificate_id"
                | "default_project_id"
                | "group_id"
                | "jti"
                | "log_id"
                | "organization_id"
                | "policy_id"
                | "project_id"
                | "saml_id"
                | "scim_id"
                | "scim_token_id"
                | "token_id"
                | "user_id"
        ) {
            id(pair.part.text()?)?;
        }
    }
    if matches!(op, "ListPolicies" | "ListAPIKeys" | "ListLogs") {
        required(s, "organization_id")?;
    }
    let review = if spec.method == Method::Get {
        None
    } else {
        let Approval::IamSecurity(expected, review, recovery) = intent.approval else {
            return Err(ContractError::Intent);
        };
        if expected != org {
            return Err(ContractError::Scope);
        }
        let needs_recovery = matches!(spec.risk, Risk::Destructive | Risk::BillableDestructive)
            || matches!(family, Family::Organization)
            || matches!(family, Family::Federation) && op != "ParseSamlMetadata"
            || matches!(family, Family::Policy) && op != "CheckPermissions";
        if needs_recovery && !recovery {
            return Err(ContractError::Intent);
        }
        Some(review)
    };
    match family {
        Family::Policy => policy::request(s, op, review),
        Family::Keys => keys::request(s, op, review),
        Family::Inventory => inventory::request(s, op),
        Family::Organization => organization::request(s, op, review),
        Family::Federation => federation::request(s, op, review),
        Family::Unknown => Err(ContractError::Route),
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let op = action(spec)?;
    match family(op) {
        Family::Policy => policy::response(s, op, data),
        Family::Keys => keys::response(s, op, data),
        Family::Inventory => inventory::response(s, op, data),
        Family::Organization => organization::response(s, op, data),
        Family::Federation => federation::response(s, op, data),
        Family::Unknown => Err(ContractError::Route),
    }
}

fn confirm(approved: bool) -> Result<()> {
    if approved {
        Ok(())
    } else {
        Err(ContractError::Intent)
    }
}

fn exact(matches: bool) -> Result<()> {
    if matches {
        Ok(())
    } else {
        Err(ContractError::Scope)
    }
}

fn optional<'a>(s: Subject<'a>, name: &str) -> Result<Option<&'a str>> {
    s.get(name).map(Part::text).transpose()
}

fn flag(s: Subject<'_>, name: &str) -> Result<Option<bool>> {
    match s.get(name) {
        None => Ok(None),
        Some(Part::Bool(value)) => Ok(Some(*value)),
        _ => Err(ContractError::Value),
    }
}

fn items<'a>(s: Subject<'a>, name: &str) -> Result<&'a [Part<'a>]> {
    match s.get(name) {
        Some(Part::Array(values)) => Ok(values),
        None => Err(ContractError::Missing),
        _ => Err(ContractError::Value),
    }
}

fn object<'a>(s: Subject<'a>, part: &'a Part<'a>) -> Result<Subject<'a>> {
    let Part::Object(fields) = part else {
        return Err(ContractError::Value);
    };
    if fields.iter().any(|f| matches!(f.part, Part::Null)) {
        return Err(ContractError::Value);
    }
    Ok(Subject { fields, ..s })
}

fn present<'a>(data: &'a Value, key: &str) -> Result<Option<&'a Value>> {
    Ok(data.get(key)?.filter(|value| value.kind() != Json::Null))
}

fn checked_id(data: &Value, field: &str) -> Result<()> {
    data.required(field)?.with_text(id)?
}

fn credential_times(data: &Value) -> Result<()> {
    if let Some(created) = present(data, "created_at")? {
        let start = created.with_text(Timestamp::parse)??;
        if let Some(expires) = present(data, "expires_at")?
            && expires.with_text(Timestamp::parse)?? <= start
        {
            return Err(ContractError::Value);
        }
    }
    Ok(())
}

fn one_time(value: &Value) -> Result<()> {
    value.with_text(|text| {
        label(text, 4_096)?;
        if text.contains(char::is_whitespace) {
            return Err(ContractError::Value);
        }
        Ok(())
    })?
}

fn target(s: Subject<'_>, path: &str, data: &Value, field: &str) -> Result<()> {
    equal(data.required(field)?, required(s, path)?)
}

fn in_filter(s: Subject<'_>, name: &str, actual: &Value) -> Result<()> {
    if let Some(Part::Array(values)) = s.query(name) {
        exact(values.iter().any(|part| echo(actual, part).is_ok()))?;
    }
    Ok(())
}

fn rows<'a>(
    data: &'a Value,
    name: &str,
    key: &str,
    check: fn(&str) -> Result<()>,
) -> Result<&'a [Value]> {
    let rows = data.required(name)?.array()?;
    unique_values(rows, Some(key), check)?;
    Ok(rows)
}

fn unique_values(values: &[Value], key: Option<&str>, check: fn(&str) -> Result<()>) -> Result<()> {
    if values.len() > 1_000 {
        return Err(ContractError::Limit);
    }
    let mut seen: alloc::vec::Vec<&Value> = alloc::vec::Vec::new();
    seen.try_reserve_exact(values.len())
        .map_err(|_| ContractError::Allocation)?;
    for row in values {
        let value = match key {
            Some(name) => row.required(name)?,
            None => row,
        };
        value.with_text(check)??;
        // Compare by borrow only: no extra unprotected copies of returned identifiers.
        let index = seen.binary_search_by(|other| {
            other
                .with_text(|a| {
                    value
                        .with_text(|b| a.cmp(b))
                        .unwrap_or(core::cmp::Ordering::Equal)
                })
                .unwrap_or(core::cmp::Ordering::Equal)
        });
        match index {
            Ok(_) => return Err(ContractError::Duplicate),
            Err(position) => seen.insert(position, value),
        }
    }
    Ok(())
}
