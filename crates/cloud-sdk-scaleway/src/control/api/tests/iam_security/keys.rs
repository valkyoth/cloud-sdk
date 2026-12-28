use super::*;
use crate::control::execute::{Delivery, Resolution};
use cloud_sdk::transport::DeliveryPhase;

const API: &str = "/iam/v1alpha1/api-keys";

fn access(n: u8) -> String {
    format!("SCW{n:017}")
}

fn issued(access: &str) -> String {
    format!(
        r#"{{"access_key":"{access}","application_id":"{APP}","default_project_id":"{PROJECT}","expires_at":"{LAST}","secret_key":"mock-not-a-credential"}}"#
    )
}

fn lifetime() -> KeyLifetime {
    KeyLifetime::Expires {
        now: ok(Timestamp::parse(FIRST)),
        at: ok(Timestamp::parse(LAST)),
    }
}

fn issue() -> Case<'static> {
    review(IamSecurity::CreateApiKey(
        IamPrincipal::Application(rid(APP)),
        Some(ok(ProjectId::new(PROJECT))),
        lifetime(),
    ))
}

fn creation() -> Result<Record<'static, CreateAPIKey>> {
    CreateAPIKey::request("automation")?
        .with(CreateAPIKey::APPLICATION_ID, APP)?
        .with(CreateAPIKey::DEFAULT_PROJECT_ID, PROJECT)?
        .with(CreateAPIKey::EXPIRES_AT, LAST)
}

fn payload() -> String {
    format!(
        r#"{{"application_id":"{APP}","expires_at":"{LAST}","default_project_id":"{PROJECT}","description":"automation"}}"#
    )
}

#[test]
fn create_observe_update_and_revoke() -> Result<()> {
    let key = access(0);
    let created = issue().exchange(
        creation()?,
        Method::Post,
        API,
        Some(&payload()),
        &issued(&key),
    );
    let material = created.data()?.get(APIKey::SECRET_KEY)?.required()?;
    assert_eq!(format!("{material:?}"), "Observed([redacted])");
    assert!(material.inspect(|value| value == "mock-not-a-credential")?);
    drop(created);
    let from_list =
        format!(r#"{{"access_key":"{key}","application_id":"{APP}","secret_key":null}}"#);
    let path = format!("{API}/{key}");
    let observed = read().exchange(
        GetAPIKey::request(&key)?,
        Method::Get,
        &path,
        None,
        &from_list,
    );
    assert!(matches!(
        observed.data()?.get(APIKey::SECRET_KEY)?,
        Presence::Null
    ));
    let page = read().exchange(
        ListAPIKeys::request()?
            .with(ListAPIKeys::ORGANIZATION_ID, ORG)?
            .with(ListAPIKeys::ACCESS_KEYS, &[&key])?
            .with(ListAPIKeys::APPLICATION_ID, APP)?,
        Method::Get,
        &format!("{API}?organization_id={ORG}&access_keys={key}&application_id={APP}"),
        None,
        &format!(r#"{{"api_keys":[{from_list}],"total_count":1}}"#),
    );
    assert_eq!(page.page().and_then(Page::total), Some(1));
    let _change = review(IamSecurity::UpdateApiKey(&key, None, Some(lifetime()))).exchange(
        UpdateAPIKey::request(&key)?.with(UpdateAPIKey::EXPIRES_AT, LAST)?,
        Method::Patch,
        &path,
        Some(&format!(r#"{{"expires_at":"{LAST}"}}"#)),
        &format!(r#"{{"access_key":"{key}","application_id":"{APP}","expires_at":"{LAST}"}}"#),
    );
    let _revoke = recovery(IamSecurity::DeleteApiKey(&key)).exchange(
        DeleteAPIKey::request(&key)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn jwt_inventory_and_revocation_use_only_identifiers() -> Result<()> {
    let token = format!(r#"{{"jti":"{OTHER}","audience_id":"{USER}","issuer_id":"{APP}"}}"#);
    let path = format!("/iam/v1alpha1/jwts/{OTHER}");
    let _get = read().exchange(GetJWT::request(OTHER)?, Method::Get, &path, None, &token);
    let page = read().exchange(
        ListJWTs::request()?.with(ListJWTs::AUDIENCE_ID, USER)?,
        Method::Get,
        &format!("/iam/v1alpha1/jwts?audience_id={USER}"),
        None,
        &format!(r#"{{"jwts":[{token}],"total_count":1}}"#),
    );
    assert_eq!(page.page().map(Page::count), Some(1));
    let _delete = recovery(IamSecurity::DeleteJwt(rid(OTHER))).exchange(
        DeleteJWT::request(OTHER)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    read().rejects(&GetJWT::request("not.a.token")?, ContractError::Value);
    read().rejects(&ListJWTs::request()?, ContractError::Missing);
    recovery(IamSecurity::DeleteJwt(rid(USER)))
        .rejects(&DeleteJWT::request(OTHER)?, ContractError::Intent);
    rejected_reply(
        read(),
        &ListJWTs::request()?.with(ListJWTs::AUDIENCE_ID, APP)?,
        &format!(r#"{{"jwts":[{token}],"total_count":1}}"#),
        ContractError::Scope,
    );
    Ok(())
}

#[test]
fn malformed_expired_or_leaked_key() -> Result<()> {
    let key = access(0);
    review(IamSecurity::DeleteApiKey(&key))
        .rejects(&DeleteAPIKey::request(&key)?, ContractError::Intent);
    review(IamSecurity::DeleteJwt(rid(OTHER)))
        .rejects(&DeleteJWT::request(OTHER)?, ContractError::Intent);
    let app = IamPrincipal::Application(rid(APP));
    let project = Some(ok(ProjectId::new(PROJECT)));
    read().rejects(&GetAPIKey::request("not-a-key")?, ContractError::Value);
    recovery(IamSecurity::DeleteApiKey(&key))
        .rejects(&DeleteAPIKey::request(&access(1))?, ContractError::Intent);
    review(IamSecurity::CreateApiKey(
        IamPrincipal::User(rid(APP)),
        project,
        lifetime(),
    ))
    .rejects(&creation()?, ContractError::Intent);
    review(IamSecurity::CreateApiKey(app, None, lifetime()))
        .rejects(&creation()?, ContractError::Intent);
    review(IamSecurity::CreateApiKey(
        app,
        project,
        KeyLifetime::Expires {
            now: Timestamp::parse(LAST)?,
            at: Timestamp::parse(LAST)?,
        },
    ))
    .rejects(&creation()?, ContractError::Value);
    issue().rejects(
        &CreateAPIKey::request("automation")?
            .with(CreateAPIKey::USER_ID, USER)?
            .with(CreateAPIKey::APPLICATION_ID, APP)?,
        ContractError::Combination,
    );
    issue().rejects(
        &CreateAPIKey::request("")?.with(CreateAPIKey::APPLICATION_ID, APP)?,
        ContractError::Value,
    );
    read().rejects(
        &ListAPIKeys::request()?
            .with(ListAPIKeys::ORGANIZATION_ID, ORG)?
            .with(ListAPIKeys::USER_ID, USER)?
            .with(ListAPIKeys::BEARER_TYPE, "application")?,
        ContractError::Combination,
    );
    read().rejects(
        &ListAPIKeys::request()?
            .with(ListAPIKeys::ORGANIZATION_ID, ORG)?
            .with(ListAPIKeys::ACCESS_KEYS, &[&key, &key])?,
        ContractError::Duplicate,
    );
    review(IamSecurity::UpdateApiKey(&key, None, None)).rejects(
        &UpdateAPIKey::request(&key)?.with_null(UpdateAPIKey::EXPIRES_AT)?,
        ContractError::Value,
    );
    rejected_reply(
        read(),
        &GetAPIKey::request(&key)?,
        &issued(&key),
        ContractError::Combination,
    );
    rejected_reply(
        issue(),
        &creation()?,
        &issued(&key).replace(APP, USER),
        ContractError::Scope,
    );
    rejected_exchange(
        issue(),
        &creation()?,
        Method::Post,
        API,
        &payload(),
        &issued(&key).replace(r#""mock-not-a-credential""#, "null"),
        ContractError::Missing,
    );
    Ok(())
}

#[test]
fn cancellation_or_revocation_race_cannot_replay() -> Result<()> {
    let key = access(0);
    let cx = recovery(IamSecurity::DeleteApiKey(&key));
    let record = DeleteAPIKey::request(&key)?;
    let path = format!("{API}/{key}");
    let headers = [RequestHeader::accept(MediaType::JSON)];
    let request = ExpectedRequest::new(Method::Delete, ok(RequestTarget::new(&path)))
        .with_headers(ok(RequestHeaders::new(&headers)));
    let missing = StatusCode::new(404).ok_or(ContractError::Value)?;
    let response = ok(ResponseFixture::error(
        missing,
        ok(FixtureBody::new(
            br#"{"type":"resource_not_found","message":"fixture"}"#,
        )),
    ))
    .with_content_type("application/json");
    let cases = [MockExchange::new(request, response)];
    for mode in 0..3 {
        let client = cx.client::<DeleteAPIKey>(&cases);
        let prepared = client.prepare(&record, cx.intent)?;
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(DeleteAPIKey::RISK), &mut storage));
        let mut dispatch = ok(plan.authorize(CLOCK()));
        let mut body = [0x55; 4096];
        let mut head = [0x55; 1024];
        if mode == 0 {
            let result = dispatch.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut head);
            assert!(
                matches!(result,Err(CallError::Execute(error)) if error.status()==Some(missing))
            );
            assert_eq!(
                dispatch.delivery(),
                Delivery::Failed(DeliveryPhase::ResponseStarted)
            );
        } else {
            if mode == 1 {
                drop(dispatch.execute_async(&client, &CLOCK, WALL, &mut body, &mut head));
            } else {
                drop(dispatch.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut head));
            }
            assert_eq!(
                dispatch.delivery(),
                Delivery::Failed(DeliveryPhase::PossiblySent)
            );
        }
        assert!(body.iter().chain(&head).all(|b| *b == 0));
        ok(dispatch.reconcile(Resolution::NotApplied));
        assert!(
            dispatch
                .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut head)
                .is_err()
        );
        assert_eq!(client.transport.is_complete(), mode == 0);
    }
    Ok(())
}

#[test]
fn protected_output_outlives_only_erased_staging() -> Result<()> {
    let key = access(0);
    let cx = issue();
    let record = creation()?;
    let path = ok(RequestTarget::new(API));
    let payload = payload();
    let headers = [
        RequestHeader::accept(MediaType::JSON),
        RequestHeader::content_type(ContentType::JSON),
    ];
    let expected = ExpectedRequest::new(Method::Post, path)
        .with_body(payload.as_bytes())
        .with_headers(ok(RequestHeaders::new(&headers)));
    let reply = issued(&key);
    let response = ResponseFixture::success(ok(FixtureBody::new(reply.as_bytes())))
        .with_content_type("application/json");
    let cases = [MockExchange::new(expected, response)];
    let client = cx.client::<CreateAPIKey>(&cases);
    let prepared = client.prepare(&record, cx.intent)?;
    let mut storage = PlanStorage::new();
    let mut plan = ok(prepared.review(decision(CreateAPIKey::RISK), &mut storage));
    let mut dispatch = ok(plan.authorize(CLOCK()));
    let mut body = [0x55; 4096];
    let mut head = [0x55; 1024];
    let output = ok(dispatch.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut head));
    assert!(body.iter().chain(&head).all(|b| *b == 0));
    let secret = output.data()?.get(APIKey::SECRET_KEY)?.required()?;
    assert!(secret.inspect(|text| text == "mock-not-a-credential")?);
    drop(output);
    assert!(
        dispatch
            .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut head)
            .is_err()
    );
    assert!(client.transport.is_complete());
    Ok(())
}
