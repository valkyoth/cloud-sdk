use super::*;

#[test]
fn configure_and_remove_scim() -> Result<()> {
    let path = format!("/iam/v1alpha1/organizations/{ORG}/scim");
    let srn = format!("srn://iam.scw.eu/scim/{APP}");
    let response = format!(r#"{{"id":"{APP}","srn":"{srn}"}}"#);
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
    assert!(
        observed
            .data()?
            .get(Scim::SRN)?
            .required()?
            .inspect(|s| s == srn)?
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
    let srn = format!("srn://iam.scw.eu/scim-tokens/{OTHER}");
    let metadata = format!(
        r#"{{"id":"{OTHER}","scim_id":"{APP}","created_at":"{FIRST}","expires_at":"{LAST}","srn":"{srn}"}}"#
    );
    let reply = format!(r#"{{"token":{metadata},"bearer_token":"inert-fixture"}}"#);
    let created = recovery(IamSecurity::CreateScimToken(rid(APP))).exchange(
        CreateScimToken::request(APP)?,
        Method::Post,
        &path,
        None,
        &reply,
    );
    assert!(
        created
            .data()?
            .get(CreateScimTokenResponse::TOKEN)?
            .required()?
            .get(ScimToken::SRN)?
            .required()?
            .inspect(|s| s == srn)?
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
fn omitted_srns_remain_distinct_from_invalid_values() -> Result<()> {
    let path = format!("/iam/v1alpha1/organizations/{ORG}/scim");
    let config = GetOrganizationScim::request(ORG)?;
    let response = read().exchange(
        config,
        Method::Get,
        &path,
        None,
        &format!(r#"{{"id":"{APP}"}}"#),
    );
    assert!(matches!(response.data()?.get(Scim::SRN)?, Presence::Absent));
    let resource = format!("/iam/v1alpha1/scim-tokens/{OTHER}");
    let metadata = read().exchange(
        GetScimToken::request(OTHER)?,
        Method::Get,
        &resource,
        None,
        &format!(r#"{{"id":"{OTHER}","scim_id":"{APP}"}}"#),
    );
    assert!(matches!(
        metadata.data()?.get(ScimToken::SRN)?,
        Presence::Absent
    ));
    for bad in [
        String::from("null"),
        String::from("\"\""),
        String::from(r#""srn://iam.scw.eu/scim/not-a-uuid""#),
        format!(r#""srn://iam.scw.eu/scim-tokens/{APP}""#),
        format!(r#""srn://iam.scw.eu/regions/fr-par/scim/{APP}""#),
        format!(r#""srn://iam.invalid/scim/{APP}""#),
    ] {
        read().rejects_body(
            &GetOrganizationScim::request(ORG)?,
            &path,
            &format!(r#"{{"id":"{APP}","srn":{bad}}}"#),
        );
    }
    for bad in [
        String::from("null"),
        String::from("\"\""),
        String::from(r#""srn://iam.scw.eu/scim-tokens/not-a-uuid""#),
        format!(r#""srn://iam.scw.eu/scim/{OTHER}""#),
        format!(r#""srn://iam.scw.eu/scim/{APP}/tokens/{OTHER}""#),
        format!(r#""srn://iam.scw.eu/scim-tokens/{OTHER}/extra""#),
    ] {
        read().rejects_body(
            &GetScimToken::request(OTHER)?,
            &resource,
            &format!(r#"{{"id":"{OTHER}","scim_id":"{APP}","srn":{bad}}}"#),
        );
    }
    Ok(())
}

#[test]
fn reject_valid_srns_for_a_different_identity() -> Result<()> {
    let path = format!("/iam/v1alpha1/organizations/{ORG}/scim");
    let body = format!(r#"{{"id":"{APP}","srn":"srn://iam.scw.eu/scim/{OTHER}"}}"#);
    rejected_exchange(
        recovery(IamSecurity::EnableScim),
        &EnableOrganizationScim::request(ORG)?,
        Method::Post,
        &path,
        "{}",
        &body,
        ContractError::Scope,
    );
    let config = GetOrganizationScim::request(ORG)?;
    rejected_reply(read(), &config, &body, ContractError::Scope);
    read().rejects_body(&config, &path, &body);

    // Both UUIDs are known, but a token SRN must identify the token, not its parent.
    let token = format!(
        r#"{{"id":"{OTHER}","scim_id":"{APP}","srn":"srn://iam.scw.eu/scim-tokens/{APP}"}}"#
    );
    let get = GetScimToken::request(OTHER)?;
    rejected_reply(read(), &get, &token, ContractError::Scope);
    read().rejects_body(&get, &format!("/iam/v1alpha1/scim-tokens/{OTHER}"), &token);
    let first = format!(
        r#"{{"id":"{USER}","scim_id":"{APP}","srn":"srn://iam.scw.eu/scim-tokens/{USER}"}}"#
    );
    let page = format!(r#"{{"scim_tokens":[{first},{token}],"total_count":2}}"#);
    let list = ListScimTokens::request(APP)?;
    rejected_reply(read(), &list, &page, ContractError::Scope);
    read().rejects_body(&list, &format!("/iam/v1alpha1/scim/{APP}/tokens"), &page);
    Ok(())
}

#[test]
fn mismatched_created_srn_never_releases_the_one_time_token() -> Result<()> {
    let cx = recovery(IamSecurity::CreateScimToken(rid(APP)));
    let request = CreateScimToken::request(APP)?;
    let path = format!("/iam/v1alpha1/scim/{APP}/tokens");
    let reply = format!(
        r#"{{"token":{{"id":"{OTHER}","scim_id":"{APP}","srn":"srn://iam.scw.eu/scim-tokens/{USER}"}},"bearer_token":"inert"}}"#
    );
    // Unlike EnableOrganizationScim, this POST has no JSON body or Content-Type.
    let accepts = [RequestHeader::accept(MediaType::JSON)];
    let expected = ExpectedRequest::new(Method::Post, ok(RequestTarget::new(&path)))
        .with_body(b"")
        .with_headers(ok(RequestHeaders::new(&accepts)));
    let received = ResponseFixture::success(ok(FixtureBody::new(reply.as_bytes())))
        .with_content_type("application/json");
    let cases = [MockExchange::new(expected, received)];
    for mode in 0..3 {
        let client = cx.client::<CreateScimToken>(&cases);
        let prepared = ok(client.prepare(&request, cx.intent));
        ok(prepared.inspect(|_, _, body| assert!(body.is_none())));
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(CreateScimToken::RISK), &mut storage));
        let mut run = ok(plan.authorize(CLOCK()));
        let mut body = [0; 4096];
        let mut headers = [0; 1024];
        let result = match mode {
            0 => run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers),
            1 => send(run.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
            _ => ready(run.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
        };
        assert!(matches!(
            result,
            Err(CallError::Decode(ContractError::Scope))
        ));
        assert_eq!(run.delivery(), crate::control::execute::Delivery::Checked);
        assert!(client.transport.is_complete());
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
    }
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
