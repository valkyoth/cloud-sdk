use super::*;
use crate::control::ControlClient;
use crate::endpoint::{ControlPlane, Destination};
use crate::identity::{
    AccountScope, ApiVersion, Locality, LocalityPolicy, OrganizationId, ProjectId, Zone,
};
use cloud_sdk::operation::{
    CurrencyCode, ExecutionPermitError, PreparedExecutionError, ResponsePolicyError,
};
use cloud_sdk::transport::{
    ContentType, DeliveryClassified, DeliveryPhase, HeaderSensitivity, MediaType, RequestHeader,
    RequestHeaders, ResponseHeaders, StatusCode,
};
use cloud_sdk::{operation_id, service_id};
use cloud_sdk_testkit::{
    ExpectedRequest, FixtureBody, MockError, MockExchange, MockTransport, ResponseFixture,
};
use core::future::Future;
use core::task::{Context, Poll, Waker};

mod cancellation;
mod failures;
mod matrix;
mod review;

pub(super) fn ok<T, E: core::fmt::Debug>(value: Result<T, E>) -> T {
    value.unwrap_or_else(|error| unreachable!("fixture rejected: {error:?}"))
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

pub(super) const AT: fn(u64) -> PermitTimestamp = PermitTimestamp::from_seconds;
const WALL: WallClockTimestamp = WallClockTimestamp::new(1_750_000_000);
const PATH: &str = "/instance/v1/zones/fr-par-1/servers";
const PROJECT: &str = "11111111-1111-4111-8111-111111111111";
const ORG: &str = "22222222-2222-4222-8222-222222222222";
const READ_HEADERS: &[RequestHeader<'_>] = &[RequestHeader::accept(MediaType::JSON)];
const WRITE_HEADERS: &[RequestHeader<'_>] = &[
    RequestHeader::accept(MediaType::JSON),
    RequestHeader::content_type(ContentType::JSON),
];

fn route() -> ControlPlane {
    ok(ControlPlane::new(
        service_id!("instance"),
        ApiVersion::V1,
        Locality::Zonal(Zone::FrPar1),
        LocalityPolicy::Zones(&[Zone::FrPar1]),
    ))
}

fn account() -> AccountScope<'static> {
    AccountScope::OrganizationProject {
        organization: ok(OrganizationId::new(ORG)),
        project: ok(ProjectId::new(PROJECT)),
    }
}

fn destination() -> Destination<'static> {
    ok(Destination::control(route(), account()))
}

pub(super) fn call(risk: Risk, success: Success) -> Call<'static> {
    let read = matches!(risk, Risk::Read | Risk::BillableRead);
    Call {
        destination: destination(),
        target: ok(RequestTarget::new(PATH)),
        method: if read { Method::Get } else { Method::Post },
        operation: operation_id!("instance_v1_fixture"),
        risk,
        precondition: false,
        body: (!read).then_some(b"{}".as_slice()),
        binary: false,
        success,
    }
}

pub(super) fn decision(risk: Risk) -> Decision<'static> {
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
        context: ok(PermitContext::new(b"context")),
        validity: ok(PermitValidity::new(AT(1), AT(10))),
    }
}

fn fixture<'a>(status: StatusCode, bytes: &'a [u8], media: Option<&'a str>) -> ResponseFixture<'a> {
    let body = ok(FixtureBody::new(bytes));
    let fixture = if status.is_success() {
        ok(ResponseFixture::success_at(status, body))
    } else {
        ok(ResponseFixture::error(status, body))
    };
    match media {
        Some(media) => fixture.with_content_type(media),
        None => fixture,
    }
}

fn client<'a>(exchanges: &'a [MockExchange<'a>]) -> ControlClient<'a, MockTransport<'a>> {
    let transport = MockTransport::new(exchanges).with_endpoint(destination().identity());
    ok(ControlClient::with_trusted_transport(
        route(),
        account(),
        transport,
    ))
}

fn dispatch<'b, 'r>(
    mode: u8,
    call: Call<'r>,
    expected: &'r [RequestHeader<'r>],
    fixture: ResponseFixture<'r>,
    body: &'b mut [u8],
    headers: &'b mut [u8],
) -> (Result<Response<'b>, ExecuteError<MockError>>, Delivery) {
    let request = ExpectedRequest::new(call.method, call.target)
        .with_body(call.body.unwrap_or_default())
        .with_headers(ok(RequestHeaders::new(expected)));
    let cases = [MockExchange::new(request, fixture)];
    let client = client(&cases);
    let risk = call.risk;
    let mut storage = PlanStorage::new();
    let mut plan = ok(call.plan(decision(risk), &mut storage));
    assert_eq!(plan.risk(), risk);
    assert_eq!(plan.operation(), operation_id!("instance_v1_fixture"));
    let mut run = ok(plan.authorize(AT(1)));
    assert_eq!(run.delivery(), Delivery::Unattempted);
    let now = || AT(2);
    let response = match mode {
        0 => run.execute_blocking(&client, &now, WALL, body, headers),
        1 => send(run.execute_async(&client, &now, WALL, body, headers)),
        _ => ready(run.execute_local_async(&client, &now, WALL, body, headers)),
    };
    assert!(client.transport.is_complete());
    (response, run.delivery())
}

fn header(headers: &mut ResponseHeaders<'_>, name: &str, value: &[u8]) {
    ok(headers.try_push(name, value, HeaderSensitivity::Sensitive));
}

#[test]
fn local_only_transport_can_execute_and_conclude_a_reviewed_change() {
    use cloud_sdk_testkit::LocalMockTransport;
    let request = call(Risk::Mutation, Success::Empty204);
    let expected = ExpectedRequest::new(request.method, request.target)
        .with_body(b"{}")
        .with_headers(ok(RequestHeaders::new(WRITE_HEADERS)));
    let cases = [MockExchange::new(
        expected,
        fixture(StatusCode::ACCEPTED, b"", None),
    )];
    let transport = LocalMockTransport::new(&cases).with_endpoint(destination().identity());
    let client = ok(ControlClient::with_trusted_transport(
        route(),
        account(),
        transport,
    ));
    let mut storage = PlanStorage::new();
    let mut plan = ok(request.plan(decision(Risk::Mutation), &mut storage));
    let mut dispatch = ok(plan.authorize(AT(1)));
    let mut body = [1; 128];
    let mut headers = [1; 128];
    let stamp = core::cell::Cell::new(AT(2));
    let clock = || stamp.get();
    let result =
        ready(dispatch.execute_local_async(&client, &clock, WALL, &mut body, &mut headers));
    assert!(result.err().is_some_and(|error| error.is_pending()));
    assert_eq!(
        dispatch.delivery(),
        Delivery::Failed(DeliveryPhase::ResponseStarted)
    );
    ok(dispatch.reconcile(Resolution::NotApplied));
    assert_eq!(
        dispatch.delivery(),
        Delivery::Reconciled(Resolution::NotApplied)
    );
    assert!(matches!(
        ready(dispatch.execute_local_async(&client, &clock, WALL, &mut body, &mut headers)),
        Err(ExecuteError::Authorization(ExecutionPermitError::Spent))
    ));
    assert!(client.transport.is_complete());
}

#[cfg(feature = "blocking-rustls")]
#[test]
fn official_blocking_adapter_satisfies_dispatch_bounds() {
    use cloud_sdk_reqwest::blocking::BlockingNamedHeaderClient;
    let _ = Dispatch::execute_blocking::<BlockingNamedHeaderClient, fn() -> PermitTimestamp>;
}

#[cfg(feature = "async-rustls")]
#[test]
fn official_async_adapter_satisfies_both_dispatch_bounds() {
    use cloud_sdk_reqwest::asynchronous::AsyncNamedHeaderClient;
    let _ = Dispatch::execute_async::<AsyncNamedHeaderClient, fn() -> PermitTimestamp>;
    let _ = Dispatch::execute_local_async::<AsyncNamedHeaderClient, fn() -> PermitTimestamp>;
}
