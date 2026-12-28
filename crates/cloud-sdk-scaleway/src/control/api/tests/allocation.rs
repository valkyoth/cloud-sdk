//! Allocation failures before and after the single-use dispatch boundary.

use super::*;
use crate::allocation::Site;
use crate::control::account::v3::project::{GetProject, UpdateProject};
use crate::control::execute::{Delivery, ExecuteError, PlanError};
use cloud_sdk::operation::ExecutionPermitError;
use cloud_sdk::transport::{DeliveryClassified, DeliveryPhase};

const BODY: &[u8] = br#"{"name":"Private"}"#;

fn scope() -> Case<'static> {
    Case {
        account: project(),
        intent: Intent::default().sensitive(),
        ..Case::default()
    }
}

fn exchange<'a>(method: Method, path: &'a str, response: &'a str) -> MockExchange<'a> {
    const GET: &[RequestHeader<'_>] = &[RequestHeader::accept(MediaType::JSON)];
    const PATCH: &[RequestHeader<'_>] = &[
        RequestHeader::accept(MediaType::JSON),
        RequestHeader::content_type(ContentType::JSON),
    ];
    let (headers, data): (&[RequestHeader<'_>], &[u8]) = if method == Method::Get {
        (GET, b"")
    } else {
        (PATCH, BODY)
    };
    let expected = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
        .with_headers(ok(RequestHeaders::new(headers)))
        .with_body(data);
    let response = ResponseFixture::success(ok(FixtureBody::new(response.as_bytes())))
        .with_content_type("application/json");
    MockExchange::new(expected, response)
}

fn response() -> alloc::string::String {
    alloc::format!(r#"{{"name":"Private","id":"{PROJECT}","organization_id":"{ORG}"}}"#)
}

#[test]
fn failed_read_preparation_clears_output_without_sending() -> Result<()> {
    let cx = scope();
    let request = GetProject::request(PROJECT)?;
    let path = alloc::format!("/account/v3/projects/{PROJECT}");
    let response = response();
    let cases = [exchange(Method::Get, &path, &response)];
    for mode in 0..3 {
        let client = cx.client::<GetProject>(&cases);
        let mut body = [0xa5; 256];
        let mut head = [0xa5; 256];
        let read = |b: &mut [u8], h: &mut [u8]| match mode {
            0 => client.read_blocking(&request, cx.intent, WALL, b, h),
            1 => send(client.read_async(&request, cx.intent, WALL, b, h)),
            _ => ready(client.read_local_async(&request, cx.intent, WALL, b, h)),
        };
        let Err(error) = Site::Snapshot.fail_after(0, || read(&mut body, &mut head)) else {
            unreachable!("failed snapshot returned output")
        };
        assert!(matches!(
            error,
            CallError::Contract(ContractError::Allocation)
        ));
        assert_eq!(error.delivery_phase(), DeliveryPhase::NotSent);
        assert!(body.iter().chain(&head).all(|b| *b == 0));
        assert_eq!(client.transport.remaining(), 1);
        // Only a new, explicit invocation can consume the still available exchange.
        assert!(ok(read(&mut body, &mut head)).data().is_ok());
        assert!(client.transport.is_complete());
    }
    Ok(())
}

#[test]
fn failed_body_or_review_never_mints_authority() -> Result<()> {
    let cx = scope();
    let request = UpdateProject::request(PROJECT)?.with(UpdateProject::NAME, "Private")?;
    let path = alloc::format!("/account/v3/projects/{PROJECT}");
    let response = response();
    let cases = [exchange(Method::Patch, &path, &response)];
    let client = cx.client::<UpdateProject>(&cases);
    // Target storage succeeds before the independent body reservation fails.
    let result = Site::Snapshot.fail_after(1, || client.prepare(&request, cx.intent));
    assert_eq!(result.err(), Some(ContractError::Allocation));
    assert_eq!(client.transport.remaining(), 1);

    let prepared = client.prepare(&request, cx.intent)?;
    let mut storage = PlanStorage::new();
    let failure = Site::Fingerprint.fail_after(0, || {
        prepared
            .review(decision(UpdateProject::RISK), &mut storage)
            .err()
    });
    assert!(matches!(failure, Some(PlanError::Allocation)));
    assert!(prepared.inspect(|method, target, body| {
        method == Method::Patch && target == path && body == Some(BODY)
    })?);
    let mut fresh = ok(prepared.review(decision(UpdateProject::RISK), &mut storage));
    assert_eq!(
        ok(fresh.authorize(CLOCK())).delivery(),
        Delivery::Unattempted
    );
    assert_eq!(client.transport.remaining(), 1);
    Ok(())
}

#[test]
fn checked_response_allocation_failure_cannot_restore_authority() -> Result<()> {
    let cx = scope();
    let request = UpdateProject::request(PROJECT)?.with(UpdateProject::NAME, "Private")?;
    let path = alloc::format!("/account/v3/projects/{PROJECT}");
    let response = response();
    // A second matching exchange makes any replay observable.
    let cases = core::array::from_fn::<_, 2, _>(|_| exchange(Method::Patch, &path, &response));
    for mode in 0..3 {
        let client = cx.client::<UpdateProject>(&cases);
        let prepared = client.prepare(&request, cx.intent)?;
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(UpdateProject::RISK), &mut storage));
        let mut attempt = ok(plan.authorize(CLOCK()));
        let mut body = [0xa5; 256];
        let mut head = [0xa5; 256];
        let result = Site::Json.fail_after(1, || match mode {
            0 => attempt.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut head),
            1 => send(attempt.execute_async(&client, &CLOCK, WALL, &mut body, &mut head)),
            _ => ready(attempt.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut head)),
        });
        let Err(error) = result else {
            unreachable!("partial checked response escaped")
        };
        assert!(matches!(
            error,
            CallError::Decode(ContractError::Allocation)
        ));
        assert_eq!(error.delivery_phase(), DeliveryPhase::ResponseStarted);
        assert!(!alloc::format!("{error:?}").contains("Private"));
        assert!(body.iter().chain(&head).all(|b| *b == 0));
        assert_eq!(attempt.delivery(), Delivery::Checked);
        assert_eq!(client.transport.remaining(), 1);
        assert!(matches!(
            attempt.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut head),
            Err(CallError::Execute(ExecuteError::Authorization(
                ExecutionPermitError::Spent
            )))
        ));
        assert_eq!(attempt.delivery(), Delivery::Checked);
        assert!(matches!(
            plan.authorize(CLOCK()),
            Err(PlanError::Authorization(
                ExecutionPermitError::AuthorityAlreadyMinted
            ))
        ));
        assert_eq!(client.transport.remaining(), 1);
    }
    Ok(())
}
