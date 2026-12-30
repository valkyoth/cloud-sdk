use super::*;
use crate::control::execute::{Delivery, ErrorKind, Resolution};
use backups::{RESTORE, backup, restore, restored, snapshot};
use cloud_sdk::transport::{DeliveryClassified, DeliveryPhase};

#[test]
fn restoration_requires_billable_destruction_remote_preconditions_and_unexpired_permit()
-> Result<()> {
    let source = parent()?;
    let saved = backup(&source, &snapshot())?;
    let types = nodes()?;
    let occupied = [("orders", Some(ok(ResourceId::new(ID))))];
    let req = restore("recovery")?;
    let checked = review(&req)
        .instance(&source)
        .snapshot(&saved)
        .nodes(&types)
        .change(Change::Restore {
            now: now(),
            occupied: &occupied,
        });
    let cx = approved(&checked);
    let client = cx.client::<v1::RestoreSnapshot>(&[]);
    let prepared = client.prepare(&req, cx.intent)?;
    let mut storage = PlanStorage::new();
    let risk = v1::RestoreSnapshot::RISK;
    assert_eq!(risk, Risk::BillableDestructive);
    for lesser in [
        Risk::Read,
        Risk::Mutation,
        Risk::BillableMutation,
        Risk::Destructive,
    ] {
        assert!(prepared.review(decision(lesser), &mut storage).is_err());
    }
    for state in [
        RemoteState::NoChange,
        RemoteState::Unchecked,
        RemoteState::Unsatisfied,
    ] {
        let mut confirm = decision(risk);
        if let Decision::Confirm { remote, .. } = &mut confirm {
            *remote = state;
        }
        assert!(prepared.review(confirm, &mut storage).is_err());
    }
    let mut plan = ok(prepared.review(decision(risk), &mut storage));
    assert!(plan.authorize(PermitTimestamp::from_seconds(10)).is_err());
    assert!(client.transport.is_complete());
    Ok(())
}

#[test]
fn cancelled_rotation_consumes_permit_and_requires_reconciliation() -> Result<()> {
    let db = parent()?;
    let users = access::users(&db)?;
    let password = sample_password(12);
    let req = v1::UpdateUser::request(ID, "report", &password)?;
    let checked = review(&req)
        .instance(&db)
        .users(&users)
        .change(Change::UpdateUser);
    let cx = approved(&checked);
    for local in [false, true] {
        let client = cx.client::<v1::UpdateUser>(&[]);
        let prepared = client.prepare(&req, cx.intent)?;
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

pub(super) fn failed<O: Operation>(
    case: Case<'_>,
    req: &Record<'_, O>,
    method: Method,
    path: &str,
    payload: &str,
    response: &str,
    conflict: bool,
) -> Result<()> {
    let request_headers = [
        RequestHeader::accept(MediaType::JSON),
        RequestHeader::content_type(ContentType::JSON),
    ];
    let request = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
        .with_body(payload.as_bytes())
        .with_headers(ok(RequestHeaders::new(&request_headers)));
    let body = ok(FixtureBody::new(response.as_bytes()));
    let fixture = if conflict {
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
        if conflict {
            let CallError::Execute(e) = error else {
                return Err(ContractError::Value);
            };
            assert_eq!(
                e.provider().and_then(|p| p.kind()),
                Some(ErrorKind::TransientState)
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

#[test]
fn restore_conflict_and_ambiguous_success_never_resubmit() -> Result<()> {
    let source = parent()?;
    let saved = backup(&source, &snapshot())?;
    let types = nodes()?;
    let occupied = [
        ("orders", Some(ok(ResourceId::new(ID)))),
        ("other", Some(ok(ResourceId::new(JOB)))),
    ];
    let req = restore("recovery")?;
    let checked = review(&req)
        .instance(&source)
        .snapshot(&saved)
        .nodes(&types)
        .change(Change::Restore {
            now: now(),
            occupied: &occupied,
        });
    let path = format!("{V1}/snapshots/{SNAP}/restore");
    for response in [
        restored().replace(COPY, ID),
        restored().replace(COPY, JOB),
        restored().replace("10000000000", "90000000000"),
        restored().replace(PROJECT, ORG),
        restored().replace(ORG, PROJECT),
        restored().replace("fr-par", "nl-ams"),
        restored().replace("recovery", "orders"),
        restored().replace("10000000000", "1000000000"),
        restored().replace("sbs_5k", "sbs_15k"),
        restored().replace("node_amount\":3", "node_amount\":1"),
        restored().replace(NODE, "other"),
        restored().replace("provisioning", "ready\",\"password\":\"echo"),
        restored().replace("provisioning", "ready\",\"status\":\"ready"),
        restored().replace("provisioning", &format!("ready\",\"snapshot_id\":\"{ID}")),
    ] {
        failed(
            approved(&checked),
            &req,
            Method::Post,
            &path,
            RESTORE,
            &response,
            false,
        )?;
    }
    failed(
        approved(&checked),
        &req,
        Method::Post,
        &path,
        RESTORE,
        r#"{"type":"transient_state","message":"restore pending"}"#,
        true,
    )
}

#[test]
fn unexpected_grants_password_echo_or_user_substitution_reject_checked_200() -> Result<()> {
    let db = parent()?;
    let users = access::users(&db)?;
    let password = sample_password(12);
    let req = v1::UpdateUser::request(ID, "report", &password)?;
    let payload = format!(r#"{{"password":"{password}"}}"#);
    let checked = review(&req)
        .instance(&db)
        .users(&users)
        .change(Change::UpdateUser);
    for response in [
        access::USER.replace("read", "db_admin"),
        access::USER.replace("orders", "admin"),
        access::USER.replace("report", "someone"),
        access::USER.replace(r#""roles""#, &format!(r#""password":"{password}","roles""#)),
        access::USER.replace(
            r#""roles""#,
            r#""connection_uri":"mongodb://example","roles""#,
        ),
        access::USER.replace(r#""roles""#, &format!(r#""instance_id":"{COPY}","roles""#)),
    ] {
        failed(
            approved(&checked),
            &req,
            Method::Patch,
            &format!("{V1}/instances/{ID}/users/report"),
            &payload,
            &response,
            false,
        )?;
    }
    let grant = v1::UserRole::object()?
        .with(v1::UserRole::ROLE, "read")?
        .with(v1::UserRole::DATABASE_NAME, "orders")?;
    let roles = [&grant];
    let request = v1::SetUserRole::request(ID, "report", &roles)?;
    let checked = review(&request)
        .instance(&db)
        .users(&users)
        .change(Change::ReplaceRoles {
            elevated: false,
            revoke_all: false,
        });
    for reply in [
        r#"{"name":"report","roles":[{"role":"read","any_database":true}]}"#,
        r#"{"name":"report","roles":[{"role":"read","database_name":"orders","database":"admin"}]}"#,
        r#"{"name":"report","roles":[{"role":"sync","database_name":"orders"}]}"#,
        r#"{"name":"report","roles":[]}"#,
    ] {
        failed(
            approved(&checked),
            &request,
            Method::Put,
            &format!("{V1}/instances/{ID}/set-user-roles"),
            r#"{"user_name":"report","roles":[{"role":"read","database_name":"orders"}]}"#,
            reply,
            false,
        )?;
    }
    Ok(())
}
