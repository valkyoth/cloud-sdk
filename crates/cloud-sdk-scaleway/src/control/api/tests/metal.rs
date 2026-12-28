use super::*;
use crate::control::{baremetal::v1::api as bm, metal::*};
use crate::identity::Zone;
use crate::wire::scalar::Timestamp;
use crate::workflow::TaskState;
use ContractError::{Duplicate, Intent as Denied, Limit, Missing, Scope, Value};
use MetalChange as Change;
use alloc::{format, string::String};
use cloud_sdk::async_resource::AsyncResourceStatus as State;

mod inventory;
mod lifecycle;
mod network;
mod orders;
mod storage;

const BM: &str = "/baremetal/v1/zones/fr-par-1";
const SERVER: &str = "33333333-3333-4333-8333-333333333333";
const OFFER: &str = "44444444-4444-4444-8444-444444444444";
const OS: &str = "55555555-5555-4555-8555-555555555555";
const KEY: &str = "66666666-6666-4666-8666-666666666666";
const OPTION: &str = "77777777-7777-4777-8777-777777777777";
const SETTING: &str = "88888888-8888-4888-8888-888888888888";
const OTHER: &str = "99999999-9999-4999-8999-999999999999";
const READY: MetalState = MetalState {
    power: MetalPower::Ready,
    protected: false,
    scheduled_deletion: false,
};

fn review<'a, O: Operation>(path: &'a [&'a str]) -> MetalReview<'a> {
    MetalReview::for_operation::<O>(project(), Zone::FrPar1, path)
}

fn cx<'a>(review: &'a MetalReview<'a>) -> Case<'a> {
    Case {
        account: project(),
        locality: Locality::Zonal(Zone::FrPar1),
        intent: Intent::default().metal(review).sensitive(),
    }
}

fn server(status: &str, fields: &str) -> String {
    format!(
        r#"{{"id":"{SERVER}","project_id":"{PROJECT}","organization_id":"{ORG}","zone":"fr-par-1","offer_id":"{OFFER}","name":"node","status":"{status}"{fields}}}"#
    )
}

fn page(collection: &str, item: &str) -> String {
    format!(r#"{{"{collection}":[{item}],"total_count":1}}"#)
}

fn one<O: Operation>(response: ControlResponse<O>) {
    assert_eq!(response.page().map(Page::count), Some(1));
    assert_eq!(response.page().and_then(Page::total), Some(1));
}

// Reuse the prepared wire bytes for hostile replies. Separate success
// fixtures independently pin the exact bytes for each marker and mode.
fn bad<O: Operation>(cx: Case<'_>, request: Record<'_, O>, body: &str, expected: ContractError) {
    let origin = cx.client::<O>(&[]);
    let prepared = ok(origin.prepare(&request, cx.intent));
    ok(prepared.inspect(|method, path, data| {
        let headers: &[RequestHeader<'_>] = if data.is_some() {
            &[
                RequestHeader::accept(MediaType::JSON),
                RequestHeader::content_type(ContentType::JSON),
            ]
        } else {
            &[RequestHeader::accept(MediaType::JSON)]
        };
        let call = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
            .with_body(data.unwrap_or_default())
            .with_headers(ok(RequestHeaders::new(headers)));
        let fixture = ResponseFixture::success(ok(FixtureBody::new(body.as_bytes())))
            .with_content_type("application/json");
        let exchanges = [MockExchange::new(call, fixture)];
        let client = cx.client::<O>(&exchanges);
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
        let mut attempt = ok(plan.authorize(CLOCK()));
        let mut bytes = [0; 8192];
        let mut headers = [0; 1024];
        let result = attempt.execute_blocking(&client, &CLOCK, WALL, &mut bytes, &mut headers);
        let Err(error) = result else {
            unreachable!("{} accepted invalid response", O::ID)
        };
        assert!(
            matches!(error,CallError::Decode(actual) if actual==expected),
            "{}: {error:?}; expected {expected:?}",
            O::ID
        );
        assert_eq!(attempt.delivery(), crate::workflow::Delivery::Checked);
        assert!(client.transport.is_complete());
        assert!(bytes.iter().chain(&headers).all(|b| *b == 0));
    }));
}
