use super::*;
use crate::control::iam::v1alpha1::api::{
    CheckPermissions, CheckPermissionsResponse, CheckPermissionsResponseResponse,
};

const PRINCIPALS: [&str; 3] = ["user_id", "group_id", "application_id"];

pub(super) fn request(s: Subject<'_>, op: &str, review: Option<IamSecurity<'_>>) -> Result<()> {
    let policy =
        |id: ResourceId<'_>| -> Result<()> { confirm(required(s, "policy_id")? == id.as_str()) };
    match (op, review) {
        ("CheckPermissions", Some(IamSecurity::CheckPermissions)) => permissions(s),
        ("ListRules", None) => id(required(s, "policy_id")?),
        ("GetPolicy", None) => Ok(()),
        ("ListPolicies", None) => {
            for name in ["policy_ids", "user_ids", "group_ids", "application_ids"] {
                if let Some(Part::Array(values)) = s.get(name) {
                    if name != "policy_ids" && flag(s, "no_principal")? == Some(true) {
                        return Err(ContractError::Combination);
                    }
                    unique(values, 1_000, id)?;
                }
            }
            if let Some(name) = optional(s, "policy_name")? {
                label(name, 64)?;
            }
            Ok(())
        }
        ("CreatePolicy", Some(IamSecurity::CreatePolicy(name, who, approved))) => {
            confirm(required(s, "name")? == name && principal(s)? == Some(who))?;
            if s.get("rules").is_none() {
                confirm(approved.is_empty())
            } else {
                rules::validate(s, approved)
            }
        }
        ("UpdatePolicy", Some(IamSecurity::UpdatePolicy(id, change))) => {
            policy(id)?;
            confirm(principal(s)? == change)
        }
        ("DeletePolicy", Some(IamSecurity::DeletePolicy(id)))
        | ("ClonePolicy", Some(IamSecurity::ClonePolicy(id))) => policy(id),
        ("SetRules", Some(IamSecurity::ReplaceRules(id, approved))) => {
            policy(id)?;
            if approved.is_empty() {
                return Err(ContractError::Combination);
            }
            rules::validate(s, approved)
        }
        ("SetRules", Some(IamSecurity::ClearRules(id))) => {
            policy(id)?;
            confirm(items(s, "rules")?.is_empty())
        }
        _ => Err(ContractError::Intent),
    }
}

fn principal(s: Subject<'_>) -> Result<Option<PolicyPrincipal<'_>>> {
    let resource = |name| ResourceId::new(required(s, name)?).map_err(|_| ContractError::Value);
    if let Some(value) = flag(s, "no_principal")? {
        if !value {
            return Err(ContractError::Combination);
        }
        return Ok(Some(PolicyPrincipal::Unassigned));
    }
    Ok(if s.get("user_id").is_some() {
        Some(PolicyPrincipal::User(resource("user_id")?))
    } else if s.get("application_id").is_some() {
        Some(PolicyPrincipal::Application(resource("application_id")?))
    } else if s.get("group_id").is_some() {
        Some(PolicyPrincipal::Group(resource("group_id")?))
    } else {
        None
    })
}

fn permissions(s: Subject<'_>) -> Result<()> {
    let permissions = items(s, "permissions")?;
    if permissions.is_empty() || permissions.len() > 100 {
        return Err(ContractError::Limit);
    }
    let mut seen = alloc::vec::Vec::new();
    seen.try_reserve_exact(permissions.len())
        .map_err(|_| ContractError::Allocation)?;
    for entry in permissions {
        let permission = object(s, entry)?;
        let key = [
            required(permission, "service")?,
            required(permission, "name")?,
            required(permission, "action")?,
        ];
        for value in key {
            rules::name(value)?;
        }
        if seen.contains(&key) {
            return Err(ContractError::Duplicate);
        }
        seen.push(key);
        match s.account().project() {
            Some(project) => exact(optional(permission, "project_id")? == Some(project.as_str()))?,
            None => exact(
                optional(permission, "organization_id")?
                    == s.account().organization().map(OrganizationId::as_str),
            )?,
        }
    }
    Ok(())
}

impl ControlResponse<CheckPermissions> {
    /// True only for a complete, nonempty sequence of explicit allow decisions.
    /// This observation does not authorize another call or survive state changes.
    pub fn all_allowed(&self) -> Result<bool> {
        let responses = self
            .data()?
            .get(CheckPermissionsResponse::RESPONSES)?
            .required()?;
        for item in responses.iter() {
            let decision = item?
                .get(CheckPermissionsResponseResponse::DECISION)?
                .required()?;
            if !decision.inspect(|s| s == "allow")? {
                return Ok(false);
            }
        }
        Ok(!responses.is_empty())
    }
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        "CheckPermissions" => {
            let responses = data.required("responses")?.array()?;
            exact(responses.len() == items(s, "permissions")?.len())?;
            for entry in responses {
                if !entry
                    .required("decision")?
                    .with_text(|v| matches!(v, "deny" | "allow"))?
                {
                    return Err(ContractError::Value);
                }
            }
            Ok(())
        }
        "ListRules" | "SetRules" => rules::response(s, op, data),
        "ListPolicies" => {
            for item in rows(data, "policies", "id", id)? {
                policy(s, op, item)?;
            }
            Ok(())
        }
        _ => policy(s, op, data),
    }
}

fn policy(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    let org = s.account().organization().ok_or(ContractError::Scope)?;
    equal(data.required("organization_id")?, org.as_str())?;
    checked_id(data, "id")?;
    let actual = data.required("id")?;
    if let Some(expected) = s.path("policy_id") {
        // A clone must have a fresh resource ID, not reuse the source.
        exact(echo(actual, expected).is_ok() != (op == "ClonePolicy"))?;
    }
    in_filter(s, "policy_ids", actual)?;
    if let Some(expected) = flag(s, "editable")? {
        exact(data.required("editable")?.boolean()? == expected)?;
    }
    if let Some(name) = s.get("name") {
        echo(data.required("name")?, name)?;
    }
    if op == "CreatePolicy" {
        let expected = match s.get("rules") {
            Some(Part::Array(rules)) => rules.len(),
            _ => 0,
        };
        let count = u64::try_from(expected).map_err(|_| ContractError::Limit)?;
        exact(validation::unsigned(data.required("nb_rules")?)? == count)?;
    }
    let unassigned = present(data, "no_principal")?
        .map(Value::boolean)
        .transpose()?
        .unwrap_or(false);
    if let Some(expected) = flag(s, "no_principal")? {
        exact(unassigned == expected)?;
    }
    let mut matched = false;
    let mut filtered = false;
    let mut assigned = false;
    for (field, filter) in PRINCIPALS
        .into_iter()
        .zip(["user_ids", "group_ids", "application_ids"])
    {
        filtered |= s.query(filter).is_some();
        if let Some(expected) = s.get(field) {
            echo(data.required(field)?, expected)?;
        }
        if let Some(value) = present(data, field)? {
            checked_id(data, field)?;
            assigned = true;
            if s.query(filter).is_some() {
                in_filter(s, filter, value)?;
                matched = true;
            }
        }
    }
    exact(assigned != unassigned && (!filtered || matched))
}
