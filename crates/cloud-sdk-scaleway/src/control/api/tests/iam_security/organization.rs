use super::*;
use UpdateOrganizationLoginMethods as Login;
use UpdateOrganizationSecuritySettings as Settings;

const HARDEN: IamSecurity<'static> = IamSecurity::SecuritySettings {
    disable_renewal: false,
    unlimited_keys: false,
};

#[test]
fn identity_alias_and_login_changes() -> Result<()> {
    let path = format!("/iam/v1alpha1/organizations/{ORG}");
    let organization = format!(
        r#"{{"id":"{ORG}","alias":"example","login_password_enabled":true,"login_saml_enabled":false}}"#
    );
    let _get = read().exchange(
        GetOrganization::request(ORG)?,
        Method::Get,
        &path,
        None,
        &organization,
    );
    let _alias = recovery(IamSecurity::SetAlias("example")).exchange(
        SetOrganizationAlias::request(ORG, "example")?,
        Method::Put,
        &format!("{path}/alias"),
        Some(r#"{"alias":"example"}"#),
        &organization,
    );
    let _login = recovery(IamSecurity::LoginMethods(LoginMethod::Password)).exchange(
        Login::request(ORG)?
            .with(Login::LOGIN_PASSWORD_ENABLED, true)?
            .with(Login::LOGIN_SAML_ENABLED, false)?,
        Method::Patch,
        &format!("{path}/login-methods"),
        Some(r#"{"login_password_enabled":true,"login_saml_enabled":false}"#),
        &organization,
    );
    Ok(())
}

#[test]
fn settings_and_reviewed_relaxation() -> Result<()> {
    let path = format!("/iam/v1alpha1/organizations/{ORG}/security-settings");
    let settings = r#"{"enforce_password_renewal":true,"grace_period_duration":"86400s","login_attempts_before_locked":5,"max_login_session_duration":"3600s","max_api_key_expiration_duration":"604800s"}"#;
    let _get = read().exchange(
        GetOrganizationSecuritySettings::request(ORG)?,
        Method::Get,
        &path,
        None,
        settings,
    );
    let _update = recovery(HARDEN).exchange(
        Settings::request(ORG)?
            .with(Settings::ENFORCE_PASSWORD_RENEWAL, true)?
            .with(Settings::GRACE_PERIOD_DURATION, "86400s")?
            .with(Settings::LOGIN_ATTEMPTS_BEFORE_LOCKED, 5)?
            .with(Settings::MAX_LOGIN_SESSION_DURATION, "3600s")?
            .with(Settings::MAX_API_KEY_EXPIRATION_DURATION, "604800s")?,
        Method::Patch,
        &path,
        Some(settings),
        &settings.replace("3600s", "3600.000s"),
    );
    let relaxed = r#"{"enforce_password_renewal":false,"max_api_key_expiration_duration":"0s"}"#;
    let request = Settings::request(ORG)?
        .with(Settings::ENFORCE_PASSWORD_RENEWAL, false)?
        .with(Settings::MAX_API_KEY_EXPIRATION_DURATION, "0s")?;
    recovery(HARDEN).rejects(&request, ContractError::Intent);
    let _explicit = recovery(IamSecurity::SecuritySettings {
        disable_renewal: true,
        unlimited_keys: true,
    })
    .exchange(request, Method::Patch, &path, Some(relaxed), relaxed);
    Ok(())
}

#[test]
fn lockout_and_implicit_weakening() -> Result<()> {
    let login = IamSecurity::LoginMethods(LoginMethod::MagicCode);
    let enabled = Login::request(ORG)?.with(Login::LOGIN_MAGIC_CODE_ENABLED, true)?;
    review(login).rejects(&enabled, ContractError::Intent);
    Case {
        intent: recovery(HARDEN)
            .intent
            .iam_security(ok(OrganizationId::new(ORG)), login),
        ..read()
    }
    .rejects(&enabled, ContractError::Intent);
    let foreign = Case {
        intent: review(login)
            .intent
            .iam_recovery(ok(OrganizationId::new(OTHER))),
        ..read()
    };
    foreign.rejects(&enabled, ContractError::Intent);
    recovery(login).rejects(
        &Login::request(ORG)?
            .with(Login::LOGIN_MAGIC_CODE_ENABLED, false)?
            .with(Login::LOGIN_SAML_ENABLED, false)?,
        ContractError::Intent,
    );
    recovery(login).rejects(
        &Login::request(ORG)?.with(Login::LOGIN_OAUTH2_ENABLED, true)?,
        ContractError::Intent,
    );
    recovery(login).rejects(
        &Login::request(OTHER)?.with(Login::LOGIN_MAGIC_CODE_ENABLED, true)?,
        ContractError::Scope,
    );
    rejected_reply(
        recovery(login),
        &enabled,
        &format!(r#"{{"id":"{ORG}","login_magic_code_enabled":false}}"#),
        ContractError::Scope,
    );
    recovery(HARDEN).rejects(&Settings::request(ORG)?, ContractError::Missing);
    recovery(HARDEN).rejects(
        &Settings::request(ORG)?.with(Settings::LOGIN_ATTEMPTS_BEFORE_LOCKED, 1)?,
        ContractError::Limit,
    );
    recovery(HARDEN).rejects(
        &Settings::request(ORG)?.with(Settings::MAX_LOGIN_SESSION_DURATION, "-0.1s")?,
        ContractError::Limit,
    );
    recovery(HARDEN).rejects(
        &Settings::request(ORG)?.with(Settings::MAX_API_KEY_EXPIRATION_DURATION, "0s")?,
        ContractError::Intent,
    );
    recovery(HARDEN).rejects(
        &Settings::request(ORG)?.with(Settings::GRACE_PERIOD_DURATION, "1 day")?,
        ContractError::Value,
    );
    rejected_reply(
        recovery(HARDEN),
        &Settings::request(ORG)?.with(Settings::LOGIN_ATTEMPTS_BEFORE_LOCKED, 5)?,
        r#"{"login_attempts_before_locked":1}"#,
        ContractError::Scope,
    );
    Ok(())
}
