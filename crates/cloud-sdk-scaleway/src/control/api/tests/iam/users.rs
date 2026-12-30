use super::*;
use alloc::string::String;

const EMAIL: &str = "member@example.invalid";

fn user(locked: bool) -> String {
    format!(
        r#"{{"id":"{USER}","organization_id":"{ORG}","username":"member","email":"{EMAIL}","locked":{locked}}}"#
    )
}

fn member_review() -> Case<'static> {
    review(IamChange::CreateMember {
        email: EMAIL,
        username: Some("member"),
        send_password_email: false,
        send_welcome_email: true,
    })
}

#[test]
fn create_guest_or_managed_member() -> Result<()> {
    let path = "/iam/v1alpha1/users";
    let guest = CreateUser::request(ORG)?.with(CreateUser::EMAIL, EMAIL)?;
    member_review().rejects(&guest, ContractError::Intent);
    let _guest = review(IamChange::InviteGuest(EMAIL)).exchange(
        guest,
        Method::Post,
        path,
        Some(&format!(
            r#"{{"organization_id":"{ORG}","email":"{EMAIL}"}}"#
        )),
        &user(false),
    );
    let info = CreateUserRequestMember::object()?
        .with(CreateUserRequestMember::EMAIL, EMAIL)?
        .with(CreateUserRequestMember::USERNAME, "member")?
        .with(CreateUserRequestMember::SEND_WELCOME_EMAIL, true)?;
    let member = CreateUser::request(ORG)?.with(CreateUser::MEMBER, &info)?;
    let _member = member_review().exchange(member,Method::Post,path,Some(&format!(
        r#"{{"organization_id":"{ORG}","member":{{"email":"{EMAIL}","send_welcome_email":true,"username":"member"}}}}"#)),&user(false));
    let leak = info.with(CreateUserRequestMember::SEND_PASSWORD_EMAIL, true)?;
    let changed = CreateUser::request(ORG)?.with(CreateUser::MEMBER, &leak)?;
    member_review().rejects(&changed, ContractError::Intent);
    member_review().rejects(
        &changed.with(CreateUser::EMAIL, EMAIL)?,
        ContractError::Combination,
    );
    review(IamChange::InviteGuest("invalid")).rejects(
        &CreateUser::request(ORG)?.with(CreateUser::EMAIL, "invalid")?,
        ContractError::Value,
    );
    Ok(())
}

#[test]
fn manage_user() -> Result<()> {
    let id = rid(USER);
    let path = format!("/iam/v1alpha1/users/{USER}");
    let reply = user(false);
    let _get = read().exchange(GetUser::request(USER)?, Method::Get, &path, None, &reply);
    let list = ListUsers::request()?
        .with(ListUsers::PAGE_SIZE, 1)?
        .with(ListUsers::PAGE, 1)?
        .with(ListUsers::ORGANIZATION_ID, ORG)?
        .with(ListUsers::USER_IDS, &[USER])?;
    let page = read().exchange(
        list,
        Method::Get,
        &format!("/iam/v1alpha1/users?page_size=1&page=1&organization_id={ORG}&user_ids={USER}"),
        None,
        &format!(r#"{{"users":[{reply}],"total_count":2}}"#),
    );
    assert_eq!(page.page().and_then(Page::total), Some(2));
    let _edit = review(IamChange::UpdateUser(id, Some(EMAIL))).exchange(
        UpdateUser::request(USER)?.with(UpdateUser::EMAIL, EMAIL)?,
        Method::Patch,
        &path,
        Some(&format!(r#"{{"email":"{EMAIL}"}}"#)),
        &reply,
    );
    let _rename = review(IamChange::UpdateUsername(id, "member")).exchange(
        UpdateUserUsername::request(USER, "member")?,
        Method::Post,
        &format!("{path}/update-username"),
        Some(r#"{"username":"member"}"#),
        &reply,
    );
    let password = sample_password(22);
    let record = UpdateUserPassword::request(USER, &password)?;
    assert_eq!(format!("{record:?}"), "Record([redacted])");
    let _password = review(IamChange::UpdatePassword(id)).exchange(
        record,
        Method::Post,
        &format!("{path}/update-password"),
        Some(&format!(r#"{{"password":"{password}"}}"#)),
        &reply,
    );
    let _lock = review(IamChange::LockUser(id)).exchange(
        LockUser::request(USER)?,
        Method::Post,
        &format!("{path}/lock"),
        Some("{}"),
        &user(true),
    );
    let _unlock = review(IamChange::UnlockUser(id)).exchange(
        UnlockUser::request(USER)?,
        Method::Post,
        &format!("{path}/unlock"),
        Some("{}"),
        &reply,
    );
    let _remove = review(IamChange::DeleteUser(id)).exchange(
        DeleteUser::request(USER)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn protected_enrollment() -> Result<()> {
    let id = rid(USER);
    let path = format!("/iam/v1alpha1/users/{USER}/mfa-otp");
    let enrollment = review(IamChange::CreateMfa(id)).exchange(
        CreateUserMFAOTP::request(USER)?,
        Method::Post,
        &path,
        Some("{}"),
        r#"{"secret":"not-an-otp-seed"}"#,
    );
    let secret = enrollment.data()?.get(MFAOTP::SECRET)?.required()?;
    assert_eq!(format!("{secret:?}"), "Observed([redacted])");
    assert!(secret.inspect(|s| s == "not-an-otp-seed")?);
    let confirmed = review(IamChange::ValidateMfa(id)).exchange(
        ValidateUserMFAOTP::request(USER, "000000")?,
        Method::Post,
        &format!("/iam/v1alpha1/users/{USER}/validate-mfa-otp"),
        Some(r#"{"one_time_password":"000000"}"#),
        r#"{"recovery_codes":["inert"]}"#,
    );
    assert_eq!(
        confirmed
            .data()?
            .get(ValidateUserMFAOTPResponse::RECOVERY_CODES)?
            .required()?
            .len(),
        1
    );
    let _remove = review(IamChange::DeleteMfa(id)).exchange(
        DeleteUserMFAOTP::request(USER)?,
        Method::Delete,
        &path,
        Some("{}"),
        "",
    );
    Ok(())
}

#[test]
fn connections() -> Result<()> {
    let id = rid(USER);
    let path = format!("/iam/v1alpha1/users/{USER}");
    let _connections = read().exchange(
        GetUserConnections::request(USER)?,
        Method::Get,
        &format!("{path}/connections"),
        None,
        &format!(
            r#"{{"connections":[{{"user":{{"id":"{OTHER}"}},"organization":{{"id":"{ORG}"}}}}]}}"#
        ),
    );
    let start = review(IamChange::InitiateConnection(id)).exchange(
        InitiateUserConnection::request(USER)?,
        Method::Post,
        &format!("{path}/initiate-connection"),
        Some("{}"),
        r#"{"token":"not-valid"}"#,
    );
    let observed = start
        .data()?
        .get(InitiateUserConnectionResponse::TOKEN)?
        .required()?;
    assert_eq!(format!("{observed:?}"), "Observed([redacted])");
    let _join = review(IamChange::JoinConnection(id)).exchange(
        JoinUserConnection::request(USER, "not-valid")?,
        Method::Post,
        &format!("{path}/join-connection"),
        Some(r#"{"token":"not-valid"}"#),
        "",
    );
    let _remove = review(IamChange::RemoveConnection(id, rid(OTHER))).exchange(
        RemoveUserConnection::request(USER, OTHER)?,
        Method::Post,
        &format!("{path}/remove-connection"),
        Some(&format!(r#"{{"target_user_id":"{OTHER}"}}"#)),
        "",
    );
    Ok(())
}

#[test]
fn stale_or_missing_identity_and_one_time_evidence() -> Result<()> {
    let id = rid(USER);
    read().rejects(
        &GetUser::request("00000000-0000-0000-0000-000000000000")?,
        ContractError::Value,
    );
    read().rejects(
        &ListUsers::request()?
            .with(ListUsers::ORGANIZATION_ID, ORG)?
            .with(ListUsers::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    review(IamChange::UpdateUser(id, None)).rejects(
        &UpdateUser::request(USER)?.with(UpdateUser::EMAIL, EMAIL)?,
        ContractError::Intent,
    );
    review(IamChange::RemoveConnection(id, id)).rejects(
        &RemoveUserConnection::request(USER, USER)?,
        ContractError::Intent,
    );
    review(IamChange::JoinConnection(id)).rejects(
        &JoinUserConnection::request(USER, "")?,
        ContractError::Value,
    );
    review(IamChange::ValidateMfa(id)).rejects(
        &ValidateUserMFAOTP::request(USER, "bad")?,
        ContractError::Value,
    );
    rejected_reply(
        read(),
        &GetUser::request(OTHER)?,
        &user(false),
        ContractError::Scope,
    );
    rejected_reply(
        review(IamChange::LockUser(id)),
        &LockUser::request(USER)?,
        &user(false),
        ContractError::Scope,
    );
    rejected_reply(
        review(IamChange::CreateMfa(id)),
        &CreateUserMFAOTP::request(USER)?,
        r#"{"secret":""}"#,
        ContractError::Value,
    );
    rejected_reply(
        review(IamChange::ValidateMfa(id)),
        &ValidateUserMFAOTP::request(USER, "000000")?,
        r#"{"recovery_codes":[]}"#,
        ContractError::Value,
    );
    Ok(())
}
