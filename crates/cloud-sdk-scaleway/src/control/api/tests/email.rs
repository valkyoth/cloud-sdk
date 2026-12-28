use super::super::email::{EmailReview, Envelope};
use super::super::transactional_email::v1alpha1::api::*;
use super::*;
use crate::identity::{MessagingArn, Region, ResourceId};
use crate::wire::scalar::{Duration, Timestamp};
use alloc::{format, string::String};
use cloud_sdk::transport::{DeliveryClassified, DeliveryPhase};

mod blocks;
mod delivery;
mod domains;
mod guards;
mod messages;
mod settings;
mod webhooks;

const BASE: &str = "/transactional-email/v1alpha1/regions/fr-par";
const DOMAIN: &str = "33333333-3333-4333-8333-333333333333";
const EMAIL: &str = "44444444-4444-4444-8444-444444444444";
const OTHER: &str = "55555555-5555-4555-8555-555555555555";
const MSG: &str = "66666666-6666-4666-8666-666666666666";
const HOOK: &str = "77777777-7777-4777-8777-777777777777";
const BLOCK: &str = "88888888-8888-4888-8888-888888888888";
const HOST: &str = "mail.example.test";
const FROM: &str = "billing@mail.example.test";
const TO: &str = "buyer+541@example.test";
const CC: &str = "ops@example.test";
const BCC: &str = "archive@example.test";
const SINCE: &str = "2026-03-01T04:05:06Z";
const UNTIL: &str = "2026-03-02T04:05:06Z";
const SUBJECT: &str = "Order 541";

fn cx() -> Case<'static> {
    Case {
        locality: Locality::Regional(Region::FrPar),
        account: project(),
        intent: Intent::default().sensitive(),
    }
}

fn approved<'a>(evidence: &'a EmailReview<'a>) -> Case<'a> {
    Case {
        intent: Intent::default().email(evidence).sensitive(),
        ..cx()
    }
}

fn project_id() -> ProjectId<'static> {
    ok(ProjectId::new(PROJECT))
}

fn domain(status: &str) -> String {
    format!(
        r#"{{"id":"{DOMAIN}","project_id":"{PROJECT}","organization_id":"{ORG}","name":"{HOST}","region":"fr-par","status":"{status}","autoconfig":false}}"#
    )
}

fn read_domain(status: &str) -> Result<ControlResponse<GetDomain>> {
    Ok(cx().exchange(
        GetDomain::request(DOMAIN)?,
        Method::Get,
        &format!("{BASE}/domains/{DOMAIN}"),
        None,
        &domain(status),
    ))
}

fn message(id: &str, recipient: &str, role: &str, status: &str) -> String {
    format!(
        r#"{{"id":"{id}","project_id":"{PROJECT}","message_id":"{MSG}","mail_from":"{FROM}","mail_rcpt":"{recipient}","rcpt_type":"{role}","subject":"{SUBJECT}","status":"{status}","created_at":"2026-03-01T10:00:00Z"}}"#
    )
}

fn envelope() -> Envelope<'static> {
    Envelope {
        from: FROM,
        to: &[TO],
        subject: SUBJECT,
        ..Envelope::default()
    }
}

type Address = CreateEmailRequestAddress;
type Header = CreateEmailRequestHeader;
type Attachment = CreateEmailRequestAttachment;

fn address(mailbox: &str) -> Result<Record<'_, Address>> {
    Address::object()?.with(Address::EMAIL, mailbox)
}

fn header<'a>(key: &'a str, value: &'a str) -> Result<Record<'a, Header>> {
    Header::object()?
        .with(Header::KEY, key)?
        .with(Header::VALUE, value)
}

// Deliberately bad 200 after one exact request. No negative exchange records
// positive coverage; error classification and cleanup matter on every path.
fn rejected<O: Operation>(
    cx: Case<'_>,
    request: &Record<'_, O>,
    method: Method,
    path: &str,
    payload: Option<&str>,
    reply: &str,
) -> Result<()> {
    failed(cx, request, method, path, payload, reply, None)
}

fn failed<O: Operation>(
    cx: Case<'_>,
    request: &Record<'_, O>,
    method: Method,
    path: &str,
    payload: Option<&str>,
    reply: &str,
    error_status: Option<StatusCode>,
) -> Result<()> {
    use crate::control::execute::{Delivery, ErrorKind};
    let headers: &[_] = if payload.is_some() {
        &[
            RequestHeader::accept(MediaType::JSON),
            RequestHeader::content_type(ContentType::JSON),
        ]
    } else {
        &[RequestHeader::accept(MediaType::JSON)]
    };
    let expected = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
        .with_body(payload.unwrap_or_default().as_bytes())
        .with_headers(ok(RequestHeaders::new(headers)));
    let response = ok(FixtureBody::new(reply.as_bytes()));
    let received = match error_status {
        Some(code) => ok(ResponseFixture::error(code, response)),
        None => ResponseFixture::success(response),
    }
    .with_content_type("application/json");
    let cases = [MockExchange::new(expected, received)];
    for mode in 0..3 {
        let client = cx.client::<O>(&cases);
        let prepared = client.prepare(request, cx.intent)?;
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
        let mut run = ok(plan.authorize(CLOCK()));
        let mut body = [1; 4096];
        let mut headers = [1; 1024];
        let result = match mode {
            0 => run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers),
            1 => send(run.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
            _ => ready(run.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
        };
        let error = result.err().ok_or(ContractError::Combination)?;
        match (&error, error_status) {
            (CallError::Execute(e), Some(code)) => {
                assert_eq!(e.status(), Some(code));
                let provider = e.provider().ok_or(ContractError::Missing)?;
                assert_eq!(provider.kind(), Some(ErrorKind::QuotasExceeded));
                assert!(!format!("{provider:?}").contains("example.test"));
                assert_eq!(
                    run.delivery(),
                    Delivery::Failed(DeliveryPhase::ResponseStarted)
                );
            }
            (CallError::Decode(_), None) => assert_eq!(run.delivery(), Delivery::Checked),
            _ => return Err(ContractError::Combination),
        }
        assert_eq!(error.delivery_phase(), DeliveryPhase::ResponseStarted);
        assert!(!format!("{error:?}").contains("example.test"));
        assert!(body.iter().chain(&headers).all(|n| *n == 0));
        assert!(client.transport.is_complete());
        assert!(
            run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
    }
    Ok(())
}
