use super::*;
use alloc::vec::Vec;

pub(super) fn check(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        "GetUserConnections" => {
            let connections = data.required("connections")?.array()?;
            ids(connections, |item| {
                Ok(item.required("user")?.required("id")?)
            })?;
            // Connections may deliberately cross organizations.
            for item in connections {
                item.required("organization")?
                    .required("id")?
                    .with_text(id)??;
            }
            return Ok(());
        }
        "InitiateUserConnection" => return secret(data.required("token")?),
        "CreateUserMFAOTP" => return secret(data.required("secret")?),
        "ValidateUserMFAOTP" => {
            let codes = data.required("recovery_codes")?.array()?;
            if codes.is_empty() || codes.len() > 100 {
                return Err(ContractError::Value);
            }
            for code in codes {
                secret(code)?;
            }
            return Ok(());
        }
        _ => {}
    }
    let (path, list, filter) = match op {
        "GetUser" | "CreateUser" | "UpdateUser" | "ListUsers" | "LockUser" | "UnlockUser"
        | "UpdateUserPassword" | "UpdateUserUsername" => ("user_id", "users", "user_ids"),
        "GetApplication" | "CreateApplication" | "UpdateApplication" | "ListApplications" => {
            ("application_id", "applications", "application_ids")
        }
        "GetGroup" | "CreateGroup" | "UpdateGroup" | "ListGroups" | "AddGroupMember"
        | "AddGroupMembers" | "SetGroupMembers" | "RemoveGroupMember" => {
            ("group_id", "groups", "group_ids")
        }
        "ListSSHKeys" | "CreateSSHKey" | "GetSSHKey" | "UpdateSSHKey" => {
            ("ssh_key_id", "ssh_keys", "ssh_key_ids")
        }
        _ => return Err(ContractError::Route),
    };
    if op.starts_with("List") {
        let rows = data.required(list)?.array()?;
        ids(rows, |item| Ok(item.required("id")?))?;
        for item in rows {
            resource(s, op, path, item)?;
            let actual = item.required("id")?;
            if let Some(Part::Array(allowed)) = s.query(filter)
                && !allowed.iter().any(|value| echo(actual, value).is_ok())
            {
                return Err(ContractError::Scope);
            }
        }
        return Ok(());
    }
    resource(s, op, path, data)?;
    for field in ["name", "email", "username"] {
        if let Some(expected) = s.get(field) {
            echo(data.required(field)?, expected)?;
        }
    }
    if let Some(Part::Object(fields)) = s.get("member") {
        let member = Subject { fields, ..s };
        for field in ["email", "username"] {
            if let Some(expected) = member.get(field) {
                echo(data.required(field)?, expected)?;
            }
        }
    }
    if matches!(op, "LockUser" | "UnlockUser")
        && data.required("locked")?.boolean()? != (op == "LockUser")
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn secret(value: &Value) -> Result<()> {
    value.with_text(|text| label(text, 4_096))?
}

// Only non-secret, canonical resource identifiers leave protected callbacks.
fn uuid(text: &str) -> Result<[u8; 36]> {
    id(text)?;
    text.as_bytes().try_into().map_err(|_| ContractError::Value)
}

fn ids<'a>(items: &'a [Value], get: fn(&'a Value) -> Result<&'a Value>) -> Result<Vec<[u8; 36]>> {
    let mut out = Vec::new();
    out.try_reserve_exact(items.len())
        .map_err(|_| ContractError::Allocation)?;
    for item in items {
        out.push(get(item)?.with_text(uuid)??);
    }
    out.sort_unstable();
    if out.windows(2).any(|p| p.first() == p.last()) {
        return Err(ContractError::Duplicate);
    }
    Ok(out)
}

fn memberships(s: Subject<'_>, op: &str, item: &Value) -> Result<()> {
    let change = matches!(
        op,
        "AddGroupMember" | "AddGroupMembers" | "SetGroupMembers" | "RemoveGroupMember"
    );
    if change || op == "CreateGroup" {
        for flag in ["all_users", "all_applications", "managed"] {
            if let Some(value) = item.get(flag)?
                && value.boolean()?
            {
                return Err(ContractError::Scope);
            }
        }
    }
    for (single, many) in [
        ("user_id", "user_ids"),
        ("application_id", "application_ids"),
    ] {
        let Some(list) = item.get(many)? else {
            if change {
                return Err(ContractError::Missing);
            }
            continue;
        };
        let received = ids(list.array()?, Ok)?;
        if op == "CreateGroup" && !received.is_empty() {
            return Err(ContractError::Scope);
        }
        if !change {
            continue;
        }
        if let Some(value) = s.get(single) {
            let present = received.binary_search(&uuid(value.text()?)?).is_ok();
            if present == (op == "RemoveGroupMember") {
                return Err(ContractError::Scope);
            }
        }
        if let Some(Part::Array(requested)) = s.get(many) {
            if op == "SetGroupMembers" && received.len() != requested.len() {
                return Err(ContractError::Scope);
            }
            for value in requested {
                if received.binary_search(&uuid(value.text()?)?).is_err() {
                    return Err(ContractError::Scope);
                }
            }
        }
    }
    Ok(())
}

fn resource(s: Subject<'_>, op: &str, path: &str, item: &Value) -> Result<()> {
    let org = s.account().organization().ok_or(ContractError::Scope)?;
    equal(item.required("organization_id")?, org.as_str())?;
    let actual = item.required("id")?;
    actual.with_text(id)??;
    if let Some(expected) = s.path(path) {
        echo(actual, expected)?;
    }
    if path == "group_id" {
        memberships(s, op, item)?;
    }
    if path == "ssh_key_id" {
        let project = item.required("project_id")?;
        project.with_text(id)??;
        if let Some(expected) = s.account().project() {
            equal(project, expected.as_str())?;
        }
        if let Some(Part::Bool(expected)) = s.get("disabled")
            && item.required("disabled")?.boolean()? != *expected
        {
            return Err(ContractError::Scope);
        }
        if let Some(key) = s.get("public_key") {
            echo(item.required("public_key")?, key)?;
        }
        if let Some(key) = item.get("public_key")? {
            key.with_text(|line| SshPublicKey::parse(line).map(|_| ()))??;
        }
    }
    Ok(())
}
