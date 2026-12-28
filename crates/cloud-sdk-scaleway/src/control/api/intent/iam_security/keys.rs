use super::*;

// Only an access-key identifier is valid in a route or list filter.
fn access_key(value: &str) -> Result<()> {
    if value.len() != 20
        || !value.starts_with("SCW")
        || !value
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, op: &str, review: Option<IamSecurity<'_>>) -> Result<()> {
    if let Some(value) = optional(s, "access_key")? {
        access_key(value)?;
    }
    let default = optional(s, "default_project_id")?;
    match (op, review) {
        ("GetAPIKey" | "GetJWT", None) => Ok(()),
        ("ListJWTs", None) => id(required(s, "audience_id")?),
        ("ListAPIKeys", None) => filters(s),
        ("CreateAPIKey", Some(IamSecurity::CreateApiKey(bearer, project, expiry))) => {
            label(required(s, "description")?, 200)?;
            let (field, id) = match bearer {
                IamPrincipal::User(id) => ("user_id", id),
                IamPrincipal::Application(id) => ("application_id", id),
            };
            confirm(
                optional(s, field)? == Some(id.as_str())
                    && default == project.map(ProjectId::as_str),
            )?;
            lifetime(s, Some(expiry))
        }
        ("UpdateAPIKey", Some(IamSecurity::UpdateApiKey(key, project, expiry))) => {
            confirm(
                required(s, "access_key")? == key && default == project.map(ProjectId::as_str),
            )?;
            if matches!(expiry, Some(KeyLifetime::ProviderDefault)) {
                return Err(ContractError::Combination);
            }
            lifetime(s, expiry)
        }
        ("DeleteAPIKey", Some(IamSecurity::DeleteApiKey(key))) => {
            confirm(required(s, "access_key")? == key)
        }
        ("DeleteJWT", Some(IamSecurity::DeleteJwt(id))) => {
            confirm(required(s, "jti")? == id.as_str())
        }
        _ => Err(ContractError::Intent),
    }
}

fn lifetime(s: Subject<'_>, expiry: Option<KeyLifetime>) -> Result<()> {
    match (optional(s, "expires_at")?, expiry) {
        (None, None | Some(KeyLifetime::ProviderDefault)) => Ok(()),
        (Some(text), Some(KeyLifetime::Expires { now, at })) => {
            if at <= now {
                return Err(ContractError::Value);
            }
            confirm(Timestamp::parse(text)? == at)
        }
        _ => Err(ContractError::Intent),
    }
}

fn filters(s: Subject<'_>) -> Result<()> {
    if let Some(Part::Array(keys)) = s.query("access_keys") {
        if s.query("access_key").is_some() {
            return Err(ContractError::Combination);
        }
        unique(keys, 1_000, access_key)?;
    }
    let kind = optional(s, "bearer_type")?;
    if !matches!(kind, None | Some("user" | "application")) {
        return Err(ContractError::Value);
    }
    for (field, expected) in [("user_id", "user"), ("application_id", "application")] {
        if s.get(field).is_some()
            && (s.get("bearer_id").is_some() || kind.is_some_and(|value| value != expected))
        {
            return Err(ContractError::Combination);
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        "ListJWTs" => {
            for item in rows(data, "jwts", "jti", id)? {
                target(s, "audience_id", item, "audience_id")?;
                checked_id(item, "issuer_id")?;
                credential_times(item)?;
            }
            Ok(())
        }
        "GetJWT" => {
            credential_times(data)?;
            target(s, "jti", data, "jti")?;
            checked_id(data, "issuer_id")?;
            checked_id(data, "audience_id")
        }
        "ListAPIKeys" => {
            for item in rows(data, "api_keys", "access_key", access_key)? {
                key(s, op, item)?;
            }
            Ok(())
        }
        _ => key(s, op, data),
    }
}

fn key(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    credential_times(data)?;
    let access = data.required("access_key")?;
    access.with_text(access_key)??;
    if let Some(expected) = s.get("access_key") {
        echo(access, expected)?;
    }
    in_filter(s, "access_keys", access)?;
    let (bearer, kind) = match (present(data, "user_id")?, present(data, "application_id")?) {
        (Some(user), None) => (user, "user"),
        (None, Some(app)) => (app, "application"),
        _ => return Err(ContractError::Combination),
    };
    bearer.with_text(id)??;
    if let Some(expected) = optional(s, "bearer_type")? {
        exact(kind == expected)?;
    }
    if let Some(expected) = s.get("bearer_id") {
        echo(bearer, expected)?;
    }
    for field in ["user_id", "application_id", "default_project_id"] {
        if let Some(expected) = s.get(field) {
            echo(data.required(field)?, expected)?;
        }
    }
    if let Some(project) = present(data, "default_project_id")? {
        project.with_text(id)??;
    }
    if let Some(expected) = optional(s, "expires_at")? {
        let expires = data.required("expires_at")?.with_text(Timestamp::parse)??;
        exact(expires == Timestamp::parse(expected)?)?;
    }
    if let Some(Part::Bool(editable)) = s.query("editable") {
        exact(data.required("editable")?.boolean()? == *editable)?;
    }
    match (op, present(data, "secret_key")?) {
        ("CreateAPIKey", Some(secret)) => one_time(secret),
        ("CreateAPIKey", None) => Err(ContractError::Missing),
        (_, Some(_)) => Err(ContractError::Combination),
        (_, None) => Ok(()),
    }
}
