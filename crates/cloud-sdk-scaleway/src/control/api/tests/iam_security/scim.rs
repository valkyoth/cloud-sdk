use super::*;

#[test]
fn configure_and_remove_scim() -> Result<()> {
    let path = format!("/iam/v1alpha1/organizations/{ORG}/scim");
    let response = format!(r#"{{"id":"{APP}"}}"#);
    let _enable = recovery(IamSecurity::EnableScim).exchange(
        EnableOrganizationScim::request(ORG)?,
        Method::Post,
        &path,
        Some("{}"),
        &response,
    );
    let observed = read().exchange(
        GetOrganizationScim::request(ORG)?,
        Method::Get,
        &path,
        None,
        &response,
    );
    assert!(
        observed
            .data()?
            .get(Scim::ID)?
            .required()?
            .inspect(|id| id == APP)?
    );
    let _remove = recovery(IamSecurity::DeleteScim(rid(APP))).exchange(
        DeleteScim::request(APP)?,
        Method::Delete,
        &format!("/iam/v1alpha1/scim/{APP}"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn provision_inspect_and_revoke_one_time_token() -> Result<()> {
    let path = format!("/iam/v1alpha1/scim/{APP}/tokens");
    let resource = format!("/iam/v1alpha1/scim-tokens/{OTHER}");
    let metadata = format!(
        r#"{{"id":"{OTHER}","scim_id":"{APP}","created_at":"{FIRST}","expires_at":"{LAST}"}}"#
    );
    let reply = format!(r#"{{"token":{metadata},"bearer_token":"inert-fixture"}}"#);
    let created = recovery(IamSecurity::CreateScimToken(rid(APP))).exchange(
        CreateScimToken::request(APP)?,
        Method::Post,
        &path,
        None,
        &reply,
    );
    let value = created
        .data()?
        .get(CreateScimTokenResponse::BEARER_TOKEN)?
        .required()?;
    assert_eq!(format!("{value:?}"), "Observed([redacted])");
    assert!(value.inspect(|s| s == "inert-fixture")?);
    drop(created);
    let _get = read().exchange(
        GetScimToken::request(OTHER)?,
        Method::Get,
        &resource,
        None,
        &metadata,
    );
    let page = read().exchange(
        ListScimTokens::request(APP)?.with(ListScimTokens::PAGE_SIZE, 2)?,
        Method::Get,
        &format!("{path}?page_size=2"),
        None,
        &format!(r#"{{"scim_tokens":[{metadata}],"total_count":1}}"#),
    );
    assert_eq!(page.page().and_then(Page::total), Some(1));
    let _remove = recovery(IamSecurity::DeleteScimToken(rid(OTHER))).exchange(
        DeleteScimToken::request(OTHER)?,
        Method::Delete,
        &resource,
        None,
        "",
    );
    Ok(())
}

#[test]
fn reject_cross_integration_and_stale_token() -> Result<()> {
    rejected_reply(
        read(),
        &GetScimToken::request(OTHER)?,
        &format!(
            r#"{{"id":"{OTHER}","scim_id":"{APP}","created_at":"{LAST}","expires_at":"{FIRST}"}}"#
        ),
        ContractError::Value,
    );
    let cx = recovery(IamSecurity::CreateScimToken(rid(APP)));
    let record = CreateScimToken::request(APP)?;
    review(IamSecurity::CreateScimToken(rid(APP))).rejects(&record, ContractError::Intent);
    let token = format!(r#"{{"id":"{OTHER}","scim_id":"{USER}"}}"#);
    rejected_reply(
        cx,
        &record,
        &format!(r#"{{"token":{token},"bearer_token":"inert"}}"#),
        ContractError::Scope,
    );
    rejected_reply(
        cx,
        &record,
        &format!(
            r#"{{"token":{},"bearer_token":""}}"#,
            token.replace(USER, APP)
        ),
        ContractError::Value,
    );
    rejected_reply(
        read(),
        &ListScimTokens::request(APP)?,
        &format!(r#"{{"scim_tokens":[{token}]}}"#),
        ContractError::Scope,
    );
    rejected_reply(
        read(),
        &GetScimToken::request(OTHER)?,
        &format!(r#"{{"id":"{OTHER}","scim_id":"{APP}","bearer_token":"unexpected"}}"#),
        ContractError::Combination,
    );
    recovery(IamSecurity::DeleteScimToken(rid(APP)))
        .rejects(&DeleteScimToken::request(OTHER)?, ContractError::Intent);
    Ok(())
}
