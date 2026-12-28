use super::*;
use crate::{
    control::{MailboxChange as Change, mailbox::v1alpha1::api::*},
    wire::scalar::Timestamp,
};
use alloc::{format, string::String};

const ROOT: &str = "/mailbox/v1alpha1";
const DOMAIN: &str = "33333333-3333-4333-8333-333333333333";
const BOX: &str = "44444444-4444-4444-8444-444444444444";
const ALIAS: &str = "55555555-5555-4555-8555-555555555555";
const RULE: &str = "66666666-6666-4666-8666-666666666666";
const DNS: &str = "77777777-7777-4777-8777-777777777777";
const NEW: &str = "88888888-8888-4888-8888-888888888888";
const OTHER: &str = "99999999-9999-4999-8999-999999999999";

fn public() -> Case<'static> {
    Case {
        account: project(),
        ..Case::default()
    }
}

fn private() -> Case<'static> {
    Case {
        intent: Intent::default().sensitive(),
        ..public()
    }
}

fn review<'a, O: Operation>(record: &'a Record<'a, O>, change: Change<'a>) -> MailboxReview<'a> {
    MailboxReview::new(project(), record, change)
}

fn approved<'a>(decision: &'a MailboxReview<'a>) -> Case<'a> {
    Case {
        intent: Intent::default().sensitive().mailbox(decision),
        ..public()
    }
}

// The expected bytes and fixtures are independent of the model projection.
// Rebuild the submitted record so the review must check every operand.
macro_rules! reviewed {
    ($record:expr, $change:expr, $method:ident, $target:expr, $body:expr, $reply:expr $(,)?) => {{
        let input = $record;
        let evidence = review(&input, $change);
        approved(&evidence).exchange($record, Method::$method, $target, $body, $reply)
    }};
}

mod accounts;
mod domains;
mod routing;
mod safety;

fn one<O: Operation>(response: &ControlResponse<O>) {
    assert_eq!(response.page().map(Page::count), Some(1));
    assert_eq!(response.page().and_then(Page::total), Some(1));
}

fn page(name: &str, item: &str) -> String {
    format!(r#"{{"{name}":[{item}],"total_count":"1"}}"#)
}

fn domain(status: &str, count: u32) -> String {
    format!(
        r#"{{"id":"{DOMAIN}","project_id":"{PROJECT}","organization_id":"{ORG}",
        "name":"example.test","status":"{status}","mailbox_total_count":"{count}",
        "webmail_url":"https://webmail.example.test/","imap_url":"imap.example.test",
        "pop3_url":"pop3.example.test","smtp_url":"smtp.example.test",
        "created_at":"2025-01-02T03:04:05Z","updated_at":null}}"#
    )
}

fn get_domain(status: &str, count: u32) -> Result<ControlResponse<GetDomain>> {
    Ok(public().exchange(
        GetDomain::request(DOMAIN)?,
        Method::Get,
        &format!("{ROOT}/domains/{DOMAIN}"),
        None,
        &domain(status, count),
    ))
}

fn mailbox(id: &str, part: &str, state: &str) -> String {
    let cutoff = if state == "deletion_scheduled" {
        r#""2025-05-01T12:00:00Z""#
    } else {
        "null"
    };
    format!(
        r#"{{"id":"{id}","project_id":"{PROJECT}","organization_id":"{ORG}",
        "domain_id":"{DOMAIN}","email":"{part}@example.test","status":"{state}",
        "subscription_period":"monthly","subscription_period_started_at":"2025-01-01T00:00:00Z",
        "next_subscription_period":"monthly","next_subscription_period_starts_at":"2025-02-01T00:00:00Z",
        "created_at":"2025-01-01T00:00:00Z","updated_at":"2025-01-02T00:00:00Z",
        "deletion_scheduled_at":{cutoff}}}"#
    )
}

fn get_box(state: &str) -> Result<ControlResponse<GetMailbox>> {
    Ok(private().exchange(
        GetMailbox::request(BOX)?,
        Method::Get,
        &format!("{ROOT}/mailboxes/{BOX}"),
        None,
        &mailbox(BOX, "ops", state),
    ))
}

fn alias(id: &str, local: &str, status: &str) -> String {
    format!(
        r#"{{"id":"{id}","email":"{local}@example.test","mailbox_id":"{BOX}",
        "description":"Primary","status":"{status}","created_at":null,"updated_at":null}}"#
    )
}

fn forwarding(id: &str, local: &str, status: &str) -> String {
    format!(
        r#"{{"id":"{id}","email":"{local}@outside.test","mailbox_id":"{BOX}",
        "status":"{status}","created_at":null,"updated_at":null}}"#
    )
}

fn settings(enabled: bool, copy: bool) -> String {
    format!(
        r#"{{"mailbox_id":"{BOX}","enabled":{enabled},"keep_copy":{copy},
        "created_at":null,"updated_at":null}}"#
    )
}

// Drive malformed fixtures through the real guarded response path.
fn bad<O: Operation>(case: Case<'_>, request: Record<'_, O>, body: &str, error: ContractError) {
    let origin = case.client::<O>(&[]);
    let prepared = ok(origin.prepare(&request, case.intent));
    ok(prepared.inspect(|method, target, data| {
        let headers: &[RequestHeader<'_>] = if data.is_some() {
            &[
                RequestHeader::accept(MediaType::JSON),
                RequestHeader::content_type(ContentType::JSON),
            ]
        } else {
            &[RequestHeader::accept(MediaType::JSON)]
        };
        let expected = ExpectedRequest::new(method, ok(RequestTarget::new(target)))
            .with_body(data.unwrap_or_default())
            .with_headers(ok(RequestHeaders::new(headers)));
        let reply = ResponseFixture::success(ok(FixtureBody::new(body.as_bytes())))
            .with_content_type("application/json");
        let exchanges = [MockExchange::new(expected, reply)];
        let client = case.client::<O>(&exchanges);
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
        let mut attempt = ok(plan.authorize(CLOCK()));
        let mut bytes = [0; 8192];
        let mut scratch = [0; 1024];
        let result = attempt.execute_blocking(&client, &CLOCK, WALL, &mut bytes, &mut scratch);
        assert!(
            matches!(&result, Err(CallError::Decode(actual)) if *actual == error),
            "{}: {result:?}; expected {error:?}",
            O::ID
        );
        assert!(client.transport.is_complete());
        assert_eq!(attempt.delivery(), crate::workflow::Delivery::Checked);
        assert!(bytes.iter().chain(&scratch).all(|b| *b == 0));
    }));
}
