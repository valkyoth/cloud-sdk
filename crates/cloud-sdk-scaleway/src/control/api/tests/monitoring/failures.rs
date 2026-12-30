use super::tokens::{TID, token_row};
use super::*;
use crate::control::execute::{Delivery, Resolution};
use cloud_sdk::transport::DeliveryPhase;

// Deliberately drive C14's actual protected response path, not a separately
// constructed Subject or a payload-only validator.
pub(super) fn check<O: Operation>(
    case: Case<'_>,
    request: &Record<'_, O>,
    method: Method,
    path: &str,
    data: Option<&str>,
    reply: &str,
    accept: bool,
) -> Result<()> {
    check_redaction(
        case,
        request,
        (method, path),
        data,
        reply,
        accept,
        "fixture-only",
    )
}

fn check_redaction<O: Operation>(
    case: Case<'_>,
    request: &Record<'_, O>,
    (method, path): (Method, &str),
    data: Option<&str>,
    reply: &str,
    accept: bool,
    redacted: &str,
) -> Result<()> {
    let headers: &[RequestHeader<'_>] = if data.is_some() {
        &[
            RequestHeader::accept(MediaType::JSON),
            RequestHeader::content_type(ContentType::JSON),
        ]
    } else {
        &[RequestHeader::accept(MediaType::JSON)]
    };
    let expected = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
        .with_body(data.unwrap_or_default().as_bytes())
        .with_headers(ok(RequestHeaders::new(headers)));
    let received = ResponseFixture::success(ok(FixtureBody::new(reply.as_bytes())))
        .with_content_type("application/json");
    let cases = [MockExchange::new(expected, received)];
    for mode in 0..3 {
        let client = case.client::<O>(&cases);
        let prepared = client.prepare(request, case.intent)?;
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
        let mut handle = ok(plan.authorize(CLOCK()));
        let mut body = [0x55; 4096];
        let mut head = [0x55; 1024];
        let result = match mode {
            0 => handle.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut head),
            1 => send(handle.execute_async(&client, &CLOCK, WALL, &mut body, &mut head)),
            _ => ready(handle.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut head)),
        };
        assert!(client.transport.is_complete());
        assert!(body.iter().chain(&head).all(|b| *b == 0));
        assert!(!format!("{result:?}").contains(redacted));
        if accept {
            assert!(result.is_ok());
        } else {
            assert!(matches!(result, Err(CallError::Decode(_))), "{}", O::ID);
        }
        assert!(
            handle
                .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut head)
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn endpoint_creation_must_return_a_new_id_for_this_deployment() -> Result<()> {
    let response = super::deployments::current()?;
    let old = response.data()?;
    let public = d::InputEndpointSpecPublicDetails::object()?;
    let spec = d::InputEndpointSpec::object()?.with(d::InputEndpointSpec::PUBLIC, &public)?;
    let request = d::CreateEndpoint::request(DV, &spec)?;
    let review = review::<d::CreateEndpoint>(Action::Deployment(
        &old,
        Change::AddEndpoint(Exposure::Public),
    ));
    for (id, parent) in [(ENDPOINT, DV), (OTHER, SOURCE)] {
        check(
            alpha(&review),
            &request,
            Method::Post,
            &format!("{D}/endpoints"),
            Some(&format!(
                r#"{{"deployment_id":"{DV}","endpoint_spec":{{"public":{{}}}}}}"#
            )),
            &format!(
                r#"{{"id":"{id}","deployment_id":"{parent}","region":"fr-par","public":{{}},"services":[{{"name":"grafana","port":443,"url":"https://viz.example.test"}}]}}"#
            ),
            false,
        )?;
    }
    Ok(())
}

#[test]
fn issuance_rejects_wider_grants_foreign_tenants_and_ambiguous_credentials() -> Result<()> {
    let request = r::CreateToken::request(PROJECT, "orders", &["read_only_metrics"])?;
    let approved = review::<r::CreateToken>(Action::IssueToken("orders", &[Grant::ReadMetrics]));
    let payload = format!(
        r#"{{"project_id":"{PROJECT}","name":"orders","token_scopes":["read_only_metrics"]}}"#
    );
    let response = token_row(r#""read_only_metrics""#, true);
    let verify = |row: &str, success| {
        check(
            cx(&approved),
            &request,
            Method::Post,
            &format!("{R}/tokens"),
            Some(&payload),
            row,
            success,
        )
    };
    verify(&response, true)?;
    for invalid in [
        response.replace(PROJECT, OTHER),
        response.replace("fr-par", "nl-ams"),
        response.replace("orders", "admin"),
        response.replace("fixture-only", "fixture-only secret"),
        response.replace("fixture-only", ""),
        response.replace("fixture-only", r#"fixture-only","secret_key":"another"#),
        token_row(r#""read_only_metrics","full_access_alert_manager""#, true),
        token_row(r#""read_only_metrics","read_only_metrics""#, true),
        token_row(r#""read_only_metrics""#, false),
        token_row(r#""unknown_scope""#, true),
    ] {
        verify(&invalid, false)?;
    }
    check(
        cx(&review::<r::GetToken>(Action::GetToken(ok(
            ResourceName::new(TID),
        )))),
        &r::GetToken::request(TID)?,
        Method::Get,
        &format!("{R}/tokens/{TID}"),
        None,
        &response,
        false,
    )
}

#[test]
fn abandoned_issue_revokes_local_replay_rights() -> Result<()> {
    let request = r::CreateToken::request(PROJECT, "orders", &["write_only_logs"])?;
    let approved = review::<r::CreateToken>(Action::IssueToken("orders", &[Grant::WriteLogs]));
    let case = cx(&approved);
    for local in [true, false] {
        let client = case.client::<r::CreateToken>(&[]);
        let prepared = client.prepare(&request, case.intent)?;
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(Risk::Mutation), &mut storage));
        let mut handle = ok(plan.authorize(CLOCK()));
        let mut body = [1; 512];
        let mut head = [1; 512];
        if local {
            drop(handle.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut head));
        } else {
            drop(handle.execute_async(&client, &CLOCK, WALL, &mut body, &mut head));
        }
        assert_eq!(
            handle.delivery(),
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        assert!(body.iter().chain(&head).all(|b| *b == 0));
        ok(handle.reconcile(Resolution::Partial));
        assert!(
            handle
                .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut head)
                .is_err()
        );
        assert!(client.transport.is_complete());
    }
    Ok(())
}

#[test]
fn cross_region_origins_and_tainted_links_are_data_not_authorities() -> Result<()> {
    let valid = data_source("custom");
    let case = review::<r::GetDataSource>(Action::Get(id(SOURCE)));
    for bad in [
        valid.replace("fr-par", "pl-waw"),
        valid.replace("https://", "https://fixture-only@"),
        valid.replace(".scw.cloud", ".scw.cloud?token=fixture-only"),
        valid.replace("metrics.cockpit", "logs.cockpit"),
        valid.replace(&format!("/{SOURCE}\""), &format!("/{OTHER}\"")),
        valid.replace("metrics_limits", "logs_limits"),
        valid.replace(PROJECT, ORG),
    ] {
        check(
            cx(&case),
            &r::GetDataSource::request(SOURCE)?,
            Method::Get,
            &format!("{R}/data-sources/{SOURCE}"),
            None,
            &bad,
            false,
        )?;
    }
    let source = source("scaleway")?;
    let v = source.data()?;
    let e = review::<r::GetExporter>(Action::GetExport(&v, id(EXPORT)));
    let row = super::exports::exporter();
    for bad in [
        row.replace(
            "collector.example.test",
            "fixture-only@collector.example.test",
        ),
        row.replace(SOURCE, OTHER),
        row.replace("X-Custom", "X-Auth-Token"),
        row.replace("redacted", r#"redacted","x-custom":"fixture-only"#),
        row.replace("regions/fr-par", "regions/nl-ams"),
        row.replace(
            &format!("exporters/{EXPORT}"),
            &format!("exporters/{OTHER}"),
        ),
        row.replace("/exporters/", &format!("/data-sources/{SOURCE}/exporters/")),
    ] {
        check(
            cx(&e),
            &r::GetExporter::request(EXPORT)?,
            Method::Get,
            &format!("{R}/exporters/{EXPORT}"),
            None,
            &bad,
            false,
        )?;
    }
    Ok(())
}

#[test]
fn inconsistent_bounds_contacts_and_non_subset_results_are_rejected() -> Result<()> {
    check(
        cx(&review::<r::GetConfig>(Action::Inspect)),
        &r::GetConfig::request()?,
        Method::Get,
        &format!("{R}/config"),
        None,
        &super::sources::config_row().replace("365", "2"),
        false,
    )?;
    let bad = r#"{"total_count":1,"contact_points":[{"email":{"to":"ops@example.test\r\nBcc: other@example.test"},"region":"fr-par","send_resolved_notifications":false}],"has_additional_receivers":false,"has_additional_contact_points":false}"#;
    check(
        cx(&review::<r::ListContactPoints>(Action::Inspect)),
        &r::ListContactPoints::request(PROJECT)?,
        Method::Get,
        &format!("{R}/alert-manager/contact-points?project_id={PROJECT}"),
        None,
        bad,
        false,
    )?;
    check(
        cx(&review::<r::EnableAlertRules>(Action::Rules(
            Rules::Selected(&[id(RULE)]),
        ))),
        &r::EnableAlertRules::request(PROJECT, &[RULE])?,
        Method::Post,
        &format!("{R}/alert-manager/enable-alert-rules"),
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","rule_ids":["{RULE}"]}}"#
        )),
        &format!(r#"{{"enabled_rule_ids":["{OTHER}"]}}"#),
        false,
    )
}

#[test]
fn dataviz_never_accepts_a_returned_password_wrong_parent_or_unapproved_public_endpoint()
-> Result<()> {
    let response = super::deployments::current()?;
    let old = response.data()?;
    let row = format!(r#"{{"username":"reader","deployment_id":"{DV}","region":"fr-par"}}"#);
    let password = sample_password(12);
    let body = format!(r#"{{"password":"{password}"}}"#);
    for invalid in [
        row.replace(DV, OTHER),
        row.replace("reader", "admin"),
        row.replace("fr-par", "nl-ams"),
        row.replace("reader\"", &format!(r#"reader","password":"{password}""#)),
    ] {
        check_redaction(
            alpha(&review::<d::UpdateUser>(Action::Deployment(
                &old,
                Change::User("reader"),
            ))),
            &d::UpdateUser::request(DV, "reader", &password)?,
            (Method::Patch, &format!("{D}/deployments/{DV}/users/reader")),
            Some(&body),
            &invalid,
            false,
            &password,
        )?;
    }
    let next = super::deployments::deployment().replace("orders", "renamed");
    for invalid in [
        next.replace("https://", "https://fixture-only@"),
        next.replace(
            r#""services":"#,
            &format!(r#""deployment_id":"{OTHER}","services":"#),
        ),
        next.replace(r#""services":"#, r#""password":"fixture-only","services":"#),
        next.replace(
            &format!(r#""private_network":{{"private_network_id":"{PN}"}}"#),
            r#""public":{}"#,
        ),
        next.replace("20000000000", "30000000000"),
        next.replace(PN, OTHER),
    ] {
        check(
            alpha(&review::<d::UpdateDeployment>(Action::Deployment(
                &old,
                Change::Metadata(Some("renamed"), None),
            ))),
            &d::UpdateDeployment::request(DV)?.with(d::UpdateDeployment::NAME, "renamed")?,
            Method::Patch,
            &format!("{D}/deployments/{DV}"),
            Some(r#"{"name":"renamed"}"#),
            &invalid,
            false,
        )?;
    }
    Ok(())
}
