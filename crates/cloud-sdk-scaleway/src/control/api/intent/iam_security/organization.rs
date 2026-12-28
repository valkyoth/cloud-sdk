use super::*;

const RENEW: &str = "enforce_password_renewal";
const ATTEMPTS: &str = "login_attempts_before_locked";
const GRACE: &str = "grace_period_duration";
const SESSION: &str = "max_login_session_duration";
const KEY: &str = "max_api_key_expiration_duration";

pub(super) fn request(s: Subject<'_>, op: &str, review: Option<IamSecurity<'_>>) -> Result<()> {
    match (op, review) {
        ("GetOrganization" | "GetOrganizationSecuritySettings", None) => Ok(()),
        ("SetOrganizationAlias", Some(IamSecurity::SetAlias(alias))) => {
            label(required(s, "alias")?, 63)?;
            confirm(required(s, "alias")? == alias)
        }
        ("UpdateOrganizationLoginMethods", Some(IamSecurity::LoginMethods(method))) => {
            let surviving = match method {
                LoginMethod::Password => "login_password_enabled",
                LoginMethod::OAuth2 => "login_oauth2_enabled",
                LoginMethod::MagicCode => "login_magic_code_enabled",
                LoginMethod::Saml => "login_saml_enabled",
            };
            // Omission cannot prove that a fallback login is still enabled.
            confirm(flag(s, surviving)? == Some(true))
        }
        (
            "UpdateOrganizationSecuritySettings",
            Some(IamSecurity::SecuritySettings {
                disable_renewal,
                unlimited_keys,
            }),
        ) => {
            confirm(disable_renewal == (flag(s, RENEW)? == Some(false)))?;
            if let Some(attempts) = s.get(ATTEMPTS)
                && !(3..=1_000).contains(&attempts.integer()?)
            {
                return Err(ContractError::Limit);
            }
            let minimum = Duration::new(60, 0)?;
            let zero = Duration::new(0, 0)?;
            let mut unlimited = false;
            for name in [GRACE, SESSION, KEY] {
                if let Some(text) = optional(s, name)? {
                    let duration = Duration::parse(text)?;
                    if name == KEY && duration == zero {
                        unlimited = true;
                    } else if duration < minimum {
                        return Err(ContractError::Limit);
                    }
                }
            }
            confirm(unlimited_keys == unlimited)
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    if matches!(
        op,
        "GetOrganizationSecuritySettings" | "UpdateOrganizationSecuritySettings"
    ) {
        let mut observed = false;
        for field in [RENEW, ATTEMPTS, GRACE, SESSION, KEY] {
            if let Some(value) = present(data, field)? {
                observed = true;
                if matches!(field, GRACE | SESSION | KEY) {
                    let duration = value.with_text(Duration::parse)??;
                    if duration < Duration::new(0, 0)? {
                        return Err(ContractError::Value);
                    }
                }
            }
        }
        if !observed {
            return Err(ContractError::Missing);
        }
    } else {
        target(s, "organization_id", data, "id")?;
    }
    for pair in s
        .fields
        .iter()
        .filter(|pair| pair.field.location == Location::Body)
    {
        let value = data.required(pair.field.name)?;
        match (&pair.part, pair.field.name) {
            (Part::Bool(expected), _) => exact(*expected == value.boolean()?)?,
            (Part::Text(expected), GRACE | SESSION | KEY) => {
                exact(Duration::parse(expected)? == value.with_text(Duration::parse)??)?;
            }
            _ => echo(value, &pair.part)?,
        }
    }
    Ok(())
}
