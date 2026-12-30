use super::*;
use crate::control::ControlClient;
use crate::control::execute::{
    Approval, Decision, PermitContext, PermitTimestamp, PermitValidity, PlanCost, PlanStorage,
    RemoteState, WallClockTimestamp,
};
use crate::identity::{AccountScope, OrganizationId, ProjectId};
#[cfg(feature = "std")]
use crate::std as test_std;
use cloud_sdk::operation::CurrencyCode;
use cloud_sdk::transport::{
    ContentType, MediaType, RequestHeader, RequestHeaders, RequestTarget, StatusCode,
};
use cloud_sdk_testkit::{
    ExpectedRequest, FixtureBody, MockExchange, MockTransport, ResponseFixture,
};
use core::future::Future;
use core::task::{Context, Poll, Waker};

mod account;
mod allocation;
mod analytics;
mod apple;
mod archives;
mod audit;
mod commercial;
mod compute;
mod dedicated;
mod dns;
mod edge;
mod email;
mod filesystems;
mod fixtures;
mod gateways;
mod hosting;
mod iam;
mod iam_security;
mod images;
mod inference;
mod instance_raw;
mod interlink;
mod iot;
mod kube;
mod lb;
mod mailbox;
mod metal;
mod mnq;
mod mongodb;
mod monitoring;
mod opensearch;
mod pager;
mod qaas;
mod rabbitmq;
mod rdb;
mod redis;
mod serverless;
mod sql;
mod storage;
mod streams;
mod validation;
mod vault;
mod vpc;
mod watcher;

use fixtures::sample_password;

// Only report the static contract ID and test name after a checked decode and
// a consumed exact-wire exchange. Do not write targets, fields or payloads.
fn verified<O: Operation>(mode: u8) {
    #[cfg(feature = "std")]
    {
        let label = match mode {
            0 => "blocking",
            1 => "send",
            2 => "local",
            _ => unreachable!("unknown control execution mode"),
        };
        let thread = test_std::thread::current();
        let test = thread
            .name()
            .unwrap_or_else(|| unreachable!("unnamed control fixture"));
        test_std::println!("\nSCW-EXCHANGE {} {label} {test}", O::ID);
    }
    #[cfg(not(feature = "std"))]
    assert!(mode < 3, "unknown execution mode: {}", O::ID);
}

const ORG: &str = "22222222-2222-4222-8222-222222222222";
const PROJECT: &str = "11111111-1111-4111-8111-111111111111";
const WALL: WallClockTimestamp = WallClockTimestamp::new(1_750_000_000);
const CLOCK: fn() -> PermitTimestamp = || PermitTimestamp::from_seconds(2);

fn ok<T, E: fmt::Debug>(r: core::result::Result<T, E>) -> T {
    r.unwrap_or_else(|error| unreachable!("control fixture: {error:?}"))
}

fn ready<F: Future>(future: F) -> F::Output {
    match core::pin::pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => unreachable!("mock future stalled"),
    }
}

fn send<F: Future + Send>(future: F) -> F::Output {
    ready(future)
}

fn org() -> AccountScope<'static> {
    AccountScope::Organization(ok(OrganizationId::new(ORG)))
}

fn project() -> AccountScope<'static> {
    AccountScope::OrganizationProject {
        organization: ok(OrganizationId::new(ORG)),
        project: ok(ProjectId::new(PROJECT)),
    }
}

fn decision(risk: Risk) -> Decision<'static> {
    let cost = ok(PlanCost::new(ok(CurrencyCode::new("EUR")), 2, 100, 120));
    Decision::Confirm {
        approval: match risk {
            Risk::Read => return Decision::Read,
            Risk::Mutation => Approval::Mutation,
            Risk::Destructive => Approval::Destructive,
            Risk::BillableRead => Approval::BillableRead(cost),
            Risk::BillableMutation => Approval::BillableMutation(cost),
            Risk::BillableDestructive => Approval::BillableDestructive(cost),
        },
        remote: RemoteState::Satisfied,
        context: ok(PermitContext::new(b"test")),
        validity: ok(PermitValidity::new(
            PermitTimestamp::from_seconds(1),
            PermitTimestamp::from_seconds(10),
        )),
    }
}

#[derive(Clone, Copy)]
struct Case<'a> {
    account: AccountScope<'static>,
    locality: Locality,
    intent: Intent<'a>,
}

impl Default for Case<'_> {
    fn default() -> Self {
        Self {
            account: org(),
            locality: Locality::Global,
            intent: Intent::default(),
        }
    }
}

impl Case<'_> {
    fn client<'r, O: Operation>(
        &self,
        cases: &'r [MockExchange<'r>],
    ) -> ControlClient<'r, MockTransport<'r>> {
        let route = ok(O::route(self.locality));
        let origin = ok(Destination::control(route, self.account));
        let transport = MockTransport::new(cases).with_endpoint(origin.identity());
        ok(ControlClient::with_trusted_transport(
            route,
            self.account,
            transport,
        ))
    }

    fn rejects<O: Operation>(self, request: &Record<'_, O>, error: ContractError) {
        let client = self.client::<O>(&[]);
        assert_eq!(
            client.prepare(request, self.intent).err(),
            Some(error),
            "{}",
            O::ID
        );
    }

    fn exchange<O: Operation>(
        self,
        request: Record<'_, O>,
        method: Method,
        path: &str,
        data: Option<&str>,
        response: &str,
    ) -> ControlResponse<O> {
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
        let fixture = ok(FixtureBody::new(response.as_bytes()));
        let received = if response.is_empty() {
            ok(ResponseFixture::success_at(StatusCode::NO_CONTENT, fixture))
        } else {
            ResponseFixture::success(fixture).with_content_type("application/json")
        };
        let cases = [MockExchange::new(expected, received)];
        let mut last = None;
        for mode in 0..3 {
            let client = self.client::<O>(&cases);
            let prepared = ok(client.prepare(&request, self.intent));
            ok(prepared.inspect(|actual, path_seen, body| {
                assert_eq!(actual, method);
                assert_eq!(path_seen, path);
                // Compare exact bytes without dumping a credential-bearing body on failure.
                assert!(body == data.map(str::as_bytes), "wrong body for {}", O::ID);
            }));
            let mut storage = PlanStorage::new();
            if O::RISK != Risk::Read {
                assert!(prepared.review(Decision::Read, &mut storage).is_err());
            }
            let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
            let mut dispatch = ok(plan.authorize(CLOCK()));
            let mut body = [0; 4096];
            let mut headers = [0; 1024];
            let result = match mode {
                0 => dispatch.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers),
                1 => send(dispatch.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
                _ => ready(dispatch.execute_local_async(
                    &client,
                    &CLOCK,
                    WALL,
                    &mut body,
                    &mut headers,
                )),
            };
            let decoded = result.unwrap_or_else(|e| unreachable!("{} mode {mode}: {e}", O::ID));
            assert!(client.transport.is_complete());
            assert_eq!(decoded.data().is_err(), response.is_empty());
            assert_eq!(alloc::format!("{decoded:?}"), "ControlResponse([redacted])");
            verified::<O>(mode);
            last = Some(decoded);
        }
        last.unwrap_or_else(|| unreachable!("execution modes missing"))
    }
}
