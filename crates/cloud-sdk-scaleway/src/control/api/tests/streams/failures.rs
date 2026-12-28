use super::*;
use crate::control::execute::{Delivery, Resolution};
use crate::control::mnq::v1beta1::nats::*;
use cloud_sdk::transport::DeliveryPhase;

fn issue(reply: &str, accept: bool) -> Result<()> {
    let path = format!("{N}/nats-credentials");
    let payload = format!(r#"{{"nats_account_id":"{ACCOUNT}","name":"worker-1"}}"#);
    let headers = [
        RequestHeader::accept(MediaType::JSON),
        RequestHeader::content_type(ContentType::JSON),
    ];
    let expectation = ExpectedRequest::new(Method::Post, ok(RequestTarget::new(&path)))
        .with_body(payload.as_bytes())
        .with_headers(ok(RequestHeaders::new(&headers)));
    let received = ResponseFixture::success(ok(FixtureBody::new(reply.as_bytes())))
        .with_content_type("application/json");
    let cases = [MockExchange::new(expectation, received)];
    let review = review::<CreateNatsCredentials>(StreamAction::GrantFullAccess {
        account: id(ACCOUNT),
        name: "worker-1",
    });
    let case = approved(&review);
    let request = CreateNatsCredentials::request(ACCOUNT, "worker-1")?;
    for mode in 0..3 {
        let client = case.client::<CreateNatsCredentials>(&cases);
        let prepared = client.prepare(&request, case.intent)?;
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(Risk::Mutation), &mut storage));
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
        if accept {
            let response = ok(result);
            let mut entered = false;
            assert_eq!(
                response.with_nats_credentials(id(OTHER), |_| entered = true),
                Err(ContractError::Scope)
            );
            assert!(!entered);
        } else {
            assert!(matches!(result, Err(CallError::Decode(_))));
            assert!(!format!("{result:?}").contains("protected-fixture"));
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
fn issuance_sanitizes_transport_storage_on_success_and_bad_replies() -> Result<()> {
    let secret = credential().replace(
        "\"name\"",
        r#""credentials":{"name":"client.creds","content":"protected-fixture"},"name""#,
    );
    issue(&secret, true)?;
    for invalid in [
        credential(),
        secret.replace("client.creds", "../creds"),
        secret.replace("protected-fixture", ""),
        secret.replace("protected-fixture", r#"bad\u0000content"#),
        secret.replace("protected-fixture", r#"fake","content":"protected-fixture"#),
        secret.replace(ACCOUNT, OTHER),
        secret.replace("worker-1", "other"),
    ] {
        issue(&invalid, false)?;
    }
    Ok(())
}

#[test]
fn abandoned_namespace_delete_never_replays_even_after_reconciliation() -> Result<()> {
    let r = review::<DeleteNatsAccount>(StreamAction::DestroyNats(id(ACCOUNT)));
    let case = approved(&r);
    let request = DeleteNatsAccount::request(ACCOUNT)?;
    for local in [true, false] {
        let client = case.client::<DeleteNatsAccount>(&[]);
        let prepared = client.prepare(&request, case.intent)?;
        let mut storage = PlanStorage::new();
        assert!(
            prepared
                .review(decision(Risk::Mutation), &mut storage)
                .is_err()
        );
        let mut plan = ok(prepared.review(decision(Risk::Destructive), &mut storage));
        let mut handle = ok(plan.authorize(CLOCK()));
        let mut body = [1; 512];
        let mut headers = [1; 512];
        if local {
            drop(handle.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        } else {
            drop(handle.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        }
        assert_eq!(
            handle.delivery(),
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        ok(handle.reconcile(Resolution::Partial));
        assert!(
            handle
                .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
        assert!(client.transport.is_complete());
    }
    Ok(())
}
