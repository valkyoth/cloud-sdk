use super::super::analytics::Change;
use super::*;
use crate::identity::{Region, ResourceId};
use alloc::{format, string::String};

mod lab;
mod orchestrator;
mod warehouse;

const ITEM: &str = "33333333-3333-4333-8333-333333333333";
const NETWORK: &str = "44444444-4444-4444-8444-444444444444";
const OTHER: &str = "55555555-5555-4555-8555-555555555555";
const LINK: &str = "66666666-6666-4666-8666-666666666666";

fn rid(id: &str) -> ResourceId<'_> {
    ok(ResourceId::new(id))
}

fn read() -> Case<'static> {
    Case {
        account: project(),
        locality: Locality::Regional(Region::FrPar),
        intent: Intent::default().sensitive(),
    }
}

fn catalog() -> Case<'static> {
    Case {
        account: AccountScope::Unscoped,
        intent: Intent::default(),
        ..read()
    }
}

fn review<'a>(item: &'a Change<'a>) -> Case<'a> {
    Case {
        intent: read()
            .intent
            .analytics(ok(ProjectId::new(PROJECT)), Region::FrPar, item),
        ..read()
    }
}

fn page(field: &str, entry: &str) -> String {
    format!(r#"{{"{field}":[{entry}],"total_count":1}}"#)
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
            let mut bytes = alloc::vec![0; 131_072];
            let mut headers = [0; 1024];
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
            assert!(
                run.execute_blocking(&client, &CLOCK, WALL, &mut bytes, &mut headers)
                    .is_err()
            );
            assert!(client.transport.is_complete());
        }
    }));
}
