use super::api::*;
use super::*;
use crate::control::execute::{Delivery, ErrorKind, Resolution};
use cloud_sdk::transport::{DeliveryClassified, DeliveryPhase};

#[test]
fn no_order_without_current_evidence_fresh_permit_and_cost_review() -> Result<()> {
    let order = CreateServer::request(11, &[], PROJECT)?;
    let checked = review(Access::Phoenix, &order).change(ORDER);
    let cx = case(Access::Phoenix, &checked);
    let client = cx.client::<CreateServer>(&[]);
    let prepared = client.prepare(&order, cx.intent)?;
    let mut storage = PlanStorage::new();
    assert_eq!(CreateServer::RISK, Risk::BillableMutation);
    assert!(
        prepared
            .review(decision(Risk::Mutation), &mut storage)
            .is_err()
    );
    for state in [
        RemoteState::NoChange,
        RemoteState::Unchecked,
        RemoteState::Unsatisfied,
    ] {
        let mut confirm = decision(CreateServer::RISK);
        if let Decision::Confirm { remote, .. } = &mut confirm {
            *remote = state;
        }
        assert!(prepared.review(confirm, &mut storage).is_err());
    }
    let mut plan = ok(prepared.review(decision(CreateServer::RISK), &mut storage));
    assert!(plan.authorize(PermitTimestamp::from_seconds(10)).is_err());
    assert!(client.transport.is_complete());
    Ok(())
}

#[test]
fn cancellation_spends_a_password_permit_and_clears_caller_scratch() -> Result<()> {
    use virtual_server::ChangeServerPassword as Reset;
    let observed = active_vps()?;
    let input = sample_password(16);
    let request = Reset::request("vps-42", &input)?;
    let checked = review(Access::Vps, &request).change(Change::ResetVpsPassword(&observed));
    let cx = case(Access::Vps, &checked);
    for local in [false, true] {
        let client = cx.client::<Reset>(&[]);
        let prepared = client.prepare(&request, cx.intent)?;
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(Risk::Destructive), &mut storage));
        {
            let mut dispatch = ok(plan.authorize(CLOCK()));
            let mut body = [1; 128];
            let mut headers = [1; 1024];
            if local {
                drop(dispatch.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers));
            } else {
                drop(dispatch.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers));
            }
            assert_eq!(
                dispatch.delivery(),
                Delivery::Failed(DeliveryPhase::PossiblySent)
            );
            assert!(body.iter().chain(&headers).all(|b| *b == 0));
            ok(dispatch.reconcile(Resolution::Applied));
            assert_eq!(
                dispatch.delivery(),
                Delivery::Reconciled(Resolution::Applied)
            );
            assert!(
                dispatch
                    .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                    .is_err()
            );
        }
        assert!(plan.authorize(CLOCK()).is_err());
        assert!(client.transport.is_complete());
    }
    Ok(())
}

#[test]
fn ambiguous_acceptance_and_provider_failure_do_not_trigger_duplicate_orders() -> Result<()> {
    let order = CreateServer::request(11, &[], PROJECT)?;
    let checked = review(Access::Phoenix, &order).change(ORDER);
    let path = format!("{BASE}/servers");
    let payload = format!(r#"{{"offer_id":11,"server_option_ids":[],"project_id":"{PROJECT}"}}"#);
    for response in [
        r#"{"type":"out_of_stock","message":"no capacity"}"#,
        r#"{"id":"7","provisioning_status":"delivering","offer":{"id":12,"name":"different"}}"#,
        r#"{"id":"9","id":"7","provisioning_status":"ready"}"#,
    ] {
        failed(
            case(Access::Phoenix, &checked),
            &order,
            Method::Post,
            &path,
            &payload,
            response,
            response.contains("out_of_stock"),
        )?;
    }
    let batch = CreateFailoverIPs::request(11, PROJECT, 2)?;
    let checked = review(Access::Phoenix, &batch).change(ORDER);
    failed(
        case(Access::Phoenix, &checked),
        &batch,
        Method::Post,
        &format!("{BASE}/failover-ips"),
        &format!(r#"{{"offer_id":11,"project_id":"{PROJECT}","quantity":2}}"#),
        &list("services", SERVICE),
        false,
    )
}

#[test]
fn changed_or_echoed_administrator_material_and_wrong_group_fail_closed() -> Result<()> {
    let observed = current("ready")?;
    let backup = sample_password(16);
    let request = UpdateServerBackup::request(42)?
        .with(UpdateServerBackup::PASSWORD, backup.as_str())?
        .with(UpdateServerBackup::ACL_ENABLED, true)?;
    let checked = review(Access::Phoenix, &request).change(Change::BackupAccess {
        server: &observed,
        backup_id: 9,
        widen: false,
    });
    let echoed = format!(r#"{{"id":9,"acl_enabled":true,"status":"ready","password":"{backup}"}}"#);
    for response in [
        r#"{"id":10,"acl_enabled":true,"status":"ready"}"#,
        r#"{"id":9,"acl_enabled":false,"status":"ready"}"#,
        &echoed,
    ] {
        failed(
            case(Access::Phoenix, &checked),
            &request,
            Method::Patch,
            &format!("{BASE}/servers/42/backups"),
            &format!(r#"{{"password":"{backup}","acl_enabled":true}}"#),
            response,
            false,
        )?;
    }
    let request = v2::UpdateRpnV2GroupName::request(8, "second")?;
    let checked = review(Access::RpnV2, &request).change(Change::RenameGroup);
    failed(
        case(Access::RpnV2, &checked),
        &request,
        Method::Patch,
        "/dedibox/v1/rpnv2/groups/8",
        r#"{"name":"second"}"#,
        &owned_item(7, r#""status":"active","name":"second""#),
        false,
    )?;
    let active = active_vps()?;
    let input = sample_password(16);
    let reset = virtual_server::ChangeServerPassword::request("vps-42", &input)?;
    let checked = review(Access::Vps, &reset).change(Change::ResetVpsPassword(&active));
    failed(
        case(Access::Vps, &checked),
        &reset,
        Method::Post,
        "/vps/v1/servers/vps-42/change-password",
        &format!(r#"{{"password":"{input}"}}"#),
        &virtual_item().replace(
            r#""status":"active""#,
            &format!(r#""status":"active","password":"{input}""#),
        ),
        false,
    )
}

fn failed<O: Operation>(
    case: Case<'_>,
    req: &Record<'_, O>,
    method: Method,
    path: &str,
    payload: &str,
    response: &str,
    exhausted: bool,
) -> Result<()> {
    let request_headers = [
        RequestHeader::accept(MediaType::JSON),
        RequestHeader::content_type(ContentType::JSON),
    ];
    let request = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
        .with_body(payload.as_bytes())
        .with_headers(ok(RequestHeaders::new(&request_headers)));
    let body = ok(FixtureBody::new(response.as_bytes()));
    let fixture = if exhausted {
        ok(ResponseFixture::error(
            StatusCode::new(409).ok_or(ContractError::Value)?,
            body,
        ))
    } else {
        ResponseFixture::success(body)
    };
    let cases = [MockExchange::new(
        request,
        fixture.with_content_type("application/json"),
    )];
    for mode in 0..3 {
        let client = case.client::<O>(&cases);
        let prepared = client.prepare(req, case.intent)?;
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
        let mut dispatch = ok(plan.authorize(CLOCK()));
        let mut body = [1; 4096];
        let mut headers = [1; 1024];
        let result = match mode {
            0 => dispatch.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers),
            1 => send(dispatch.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
            _ => {
                ready(dispatch.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers))
            }
        };
        let error = result.err().ok_or(ContractError::Missing)?;
        assert_eq!(error.delivery_phase(), DeliveryPhase::ResponseStarted);
        if exhausted {
            let CallError::Execute(e) = error else {
                return Err(ContractError::Value);
            };
            assert_eq!(
                e.provider().and_then(|p| p.kind()),
                Some(ErrorKind::OutOfStock)
            );
            assert_eq!(
                dispatch.delivery(),
                Delivery::Failed(DeliveryPhase::ResponseStarted)
            );
        } else {
            assert!(matches!(error, CallError::Decode(_)));
            assert_eq!(dispatch.delivery(), Delivery::Checked);
        }
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        assert!(
            dispatch
                .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
        assert!(client.transport.is_complete());
    }
    Ok(())
}
