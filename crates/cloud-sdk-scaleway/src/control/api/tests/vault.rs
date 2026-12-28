use super::super::vault::{Action, key, secret};
use super::*;
use crate::{
    control::{key_manager::v1alpha1::api as k, secret_manager::v1beta1::api as m},
    identity::{Region, ResourceId},
    wire::scalar::{Duration, Timestamp},
};
use alloc::{format, string::String};
use cloud_sdk_sanitization::SecretBuffer;

mod keys;
mod remote;
mod secrets;
mod values;
mod versions;

const KEY: &str = "33333333-3333-4333-8333-333333333333";
const SECRET: &str = "44444444-4444-4444-8444-444444444444";
const OTHER: &str = "55555555-5555-4555-8555-555555555555";

fn rid(id: &str) -> ResourceId<'_> {
    ok(ResourceId::new(id))
}
fn at(seconds: i64) -> Timestamp {
    ok(Timestamp::new(seconds, 0))
}
fn read() -> Case<'static> {
    Case {
        account: project(),
        locality: Locality::Regional(Region::FrPar),
        intent: Intent::default().sensitive(),
    }
}
fn review<'a>(action: &'a Action<'a>) -> Case<'a> {
    Case {
        intent: read().intent.vault(
            ok(ProjectId::new(PROJECT)),
            Region::FrPar,
            at(1_750_000_000),
            action,
        ),
        ..read()
    }
}
fn page(name: &str, item: &str) -> String {
    format!(r#"{{"{name}":[{item}],"total_count":1}}"#)
}

use crate::control::execute::Delivery;

// Only the reply varies here. Positive fixtures separately assert exact request bytes.
fn invalid<O: Operation>(
    cx: Case<'_>,
    request: &Record<'_, O>,
    reply: &str,
    reason: ContractError,
) {
    let planning = cx.client::<O>(&[]);
    let prepared = ok(planning.prepare(request, cx.intent));
    ok(prepared.inspect(|method, target, body| {
        let fields = &[
            RequestHeader::accept(MediaType::JSON),
            RequestHeader::content_type(ContentType::JSON),
        ];
        let headers: &[_] = if body.is_some() {
            fields
        } else {
            &[RequestHeader::accept(MediaType::JSON)]
        };
        let expected = ExpectedRequest::new(method, ok(RequestTarget::new(target)))
            .with_body(body.unwrap_or_default())
            .with_headers(ok(RequestHeaders::new(headers)));
        let fixture = ResponseFixture::success(ok(FixtureBody::new(reply.as_bytes())))
            .with_content_type("application/json");
        let cases = [MockExchange::new(expected, fixture)];
        for mode in 0..3 {
            let client = cx.client::<O>(&cases);
            let mut storage = PlanStorage::new();
            let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
            let mut run = ok(plan.authorize(CLOCK()));
            let mut bytes = alloc::vec![0xa5; 131_072];
            let mut headers = [0xa5; 1024];
            let result = match mode {
                0 => run.execute_blocking(&client, &CLOCK, WALL, &mut bytes, &mut headers),
                1 => send(run.execute_async(&client, &CLOCK, WALL, &mut bytes, &mut headers)),
                _ => {
                    ready(run.execute_local_async(&client, &CLOCK, WALL, &mut bytes, &mut headers))
                }
            };
            let Err(CallError::Decode(actual)) = result else {
                unreachable!("{} mode {mode}: expected decode error", O::ID)
            };
            assert_eq!(actual, reason, "{} mode {mode}", O::ID);
            assert_eq!(run.delivery(), Delivery::Checked);
            assert!(bytes.iter().chain(&headers).all(|b| *b == 0));
            assert!(
                run.execute_blocking(&client, &CLOCK, WALL, &mut bytes, &mut headers)
                    .is_err()
            );
            assert!(client.transport.is_complete());
        }
    }));
}

#[test]
fn product_review_is_scoped_sensitive_and_replaced() -> Result<()> {
    assert!(core::mem::size_of::<crate::control::vault::Review<'_>>() <= 128);
    let operation = k::RotateKey::request(KEY)?;
    let effect = Action::Key(keys::current(), key::Change::Rotate);
    let other = Action::Secret(secrets::current(), secret::Change::Protect);
    let cx = review(&effect);
    let project = ok(ProjectId::new(PROJECT));
    let now = at(1_750_000_000);
    for intent in [
        cx.intent.accept_contract(),
        cx.intent.vault(project, Region::FrPar, now, &other),
        Intent::default().vault(project, Region::FrPar, now, &effect),
    ] {
        Case { intent, ..cx }.rejects(&operation, ContractError::Intent);
    }
    for intent in [
        cx.intent.vault(project, Region::NlAms, now, &effect),
        cx.intent
            .vault(ok(ProjectId::new(OTHER)), Region::FrPar, now, &effect),
    ] {
        Case { intent, ..cx }.rejects(&operation, ContractError::Scope);
    }
    Ok(())
}
