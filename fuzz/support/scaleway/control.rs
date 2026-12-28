//! Public generated bindings through the SDK's in-memory transport only.
use cloud_sdk::{
    Method,
    transport::{
        DeliveryPhase, MediaType, RequestHeader, RequestHeaders, RequestTarget, StatusCode,
    },
};
use cloud_sdk_scaleway::{
    control::{
        CallError, ControlClient, ControlResponse, Intent, Operation,
        account::v3::project::{CreateProject, ListProjects, ListProjectsResponse, Project},
        execute::{
            Decision, Delivery, ErrorField, ErrorKind, PermitTimestamp, PlanStorage,
            WallClockTimestamp,
        },
    },
    endpoint::Destination,
    identity::{AccountScope, Locality, OrganizationId, ProjectId},
};
use cloud_sdk_testkit::{
    ExpectedRequest, FixtureBody, MockExchange, MockTransport, ResponseFixture,
};
use core::{
    future::Future,
    task::{Context, Poll, Waker},
};

const ORG: &str = "22222222-2222-4222-8222-222222222222";
const PROJECT: &str = "11111111-1111-4111-8111-111111111111";
const WALL: WallClockTimestamp = WallClockTimestamp::new(1_750_000_000);
const CLOCK: fn() -> PermitTimestamp = || PermitTimestamp::from_seconds(2);

fn client<'a, O: Operation>(
    cases: &'a [MockExchange<'a>],
    scope: AccountScope<'static>,
) -> ControlClient<'a, MockTransport<'a>> {
    let route = O::route(Locality::Global).expect("account route");
    let origin = Destination::control(route, scope).expect("origin");
    let mock = MockTransport::new(cases).with_endpoint(origin.identity());
    ControlClient::with_trusted_transport(route, scope, mock).expect("mock origin")
}

fn name(input: &[u8], org: OrganizationId<'static>) -> bool {
    let Ok(s) = core::str::from_utf8(input) else {
        return false;
    };
    let Ok(req) = CreateProject::request(s, ORG) else {
        return false;
    };
    let api = client::<CreateProject>(&[], AccountScope::Organization(org));
    let Ok(prepared) = api.prepare(&req, Intent::default().sensitive()) else {
        return false;
    };
    assert!(!s.trim().is_empty());
    prepared
        .inspect(|method, path, body| {
            assert_eq!(method, Method::Post);
            assert_eq!(path, "/account/v3/projects");
            let value: serde_json::Value =
                serde_json::from_slice(body.expect("object")).expect("json");
            assert_eq!(value, serde_json::json!({"name":s,"organization_id":ORG}));
        })
        .expect("prepared");
    assert!(
        prepared
            .review(Decision::Read, &mut PlanStorage::new())
            .is_err()
    );
    true
}

fn ready<F: Future>(f: F) -> F::Output {
    let Poll::Ready(value) = core::pin::pin!(f).poll(&mut Context::from_waker(Waker::noop()))
    else {
        unreachable!("in-memory exchange must complete synchronously")
    };
    value
}

#[derive(Debug, PartialEq, Eq)]
enum Observed {
    Page(usize, Option<u64>),
    Fault(ErrorKind, usize),
    Rejected,
}

fn page(result: ControlResponse<ListProjects>) -> Observed {
    assert_eq!(format!("{result:?}"), "ControlResponse([redacted])");
    let page = result.page().expect("checked page");
    assert!(page.count() <= 2);
    assert!(page.total().is_some_and(|n| n >= page.count() as u64));
    let projects = result
        .data()
        .expect("checked response")
        .get(ListProjectsResponse::PROJECTS)
        .expect("projects field")
        .required()
        .expect("projects");
    let mut count = 0;
    for project in projects.iter() {
        let project = project.expect("project");
        for (field, expected) in [(Project::ID, PROJECT), (Project::ORGANIZATION_ID, ORG)] {
            assert!(
                project
                    .get(field)
                    .expect("field")
                    .required()
                    .expect("id")
                    .inspect(|s| s == expected)
                    .expect("text")
            );
        }
        count += 1;
    }
    assert_eq!(page.count(), count);
    Observed::Page(count, page.total())
}

fn attempt(
    mode: u8,
    cases: &[MockExchange<'_>],
    org: OrganizationId<'static>,
    fault: bool,
) -> Observed {
    let api = client::<ListProjects>(
        cases,
        AccountScope::OrganizationProject {
            organization: org,
            project: ProjectId::new(PROJECT).expect("project"),
        },
    );
    let ids = [PROJECT];
    let request = ListProjects::request(ORG)
        .expect("list")
        .with(ListProjects::PAGE_SIZE, 2)
        .expect("size")
        .with(ListProjects::PROJECT_IDS, &ids)
        .expect("filter");
    let prepared = api
        .prepare(&request, Intent::default().sensitive())
        .expect("scoped read");
    let mut storage = PlanStorage::new();
    let mut plan = prepared.review(Decision::Read, &mut storage).expect("read");
    let mut dispatch = plan.authorize(CLOCK()).expect("one attempt");
    let mut body = [0xa5; 16_384];
    let mut headers = [0xa5; 1024];
    let result = match mode {
        0 => dispatch.execute_blocking(&api, &CLOCK, WALL, &mut body, &mut headers),
        1 => ready(dispatch.execute_async(&api, &CLOCK, WALL, &mut body, &mut headers)),
        2 => ready(dispatch.execute_local_async(&api, &CLOCK, WALL, &mut body, &mut headers)),
        _ => {
            drop(dispatch.execute_async(&api, &CLOCK, WALL, &mut body, &mut headers));
            assert_eq!(
                dispatch.delivery(),
                Delivery::Failed(DeliveryPhase::PossiblySent)
            );
            assert!(body.iter().chain(&headers).all(|&b| b == 0));
            assert!(
                dispatch
                    .execute_blocking(&api, &CLOCK, WALL, &mut body, &mut headers)
                    .is_err()
            );
            return Observed::Rejected;
        }
    };
    assert!(body.iter().chain(&headers).all(|&b| b == 0));
    match result {
        Ok(response) => {
            assert!(!fault);
            assert_eq!(dispatch.delivery(), Delivery::Checked);
            page(response)
        }
        Err(error) => {
            assert!(!format!("{error:?} {error}").contains("scw-marker"));
            if let CallError::Execute(e) = error
                && let Some(provider) = e.provider()
            {
                assert!(fault);
                assert_eq!(provider.status(), StatusCode::TOO_MANY_REQUESTS);
                let Ok(Some(doc)) = provider.document() else {
                    return Observed::Rejected;
                };
                assert_eq!(provider.kind(), Some(doc.kind()));
                assert!(!format!("{doc:?}").contains("scw-marker"));
                let mut n = 0;
                doc.visit_details(|_| n += 1).expect("validated details");
                if doc.kind() == ErrorKind::MessageOnly {
                    assert_eq!(
                        doc.with_text(ErrorField::Message, |s| !s.is_empty()),
                        Ok(Some(true))
                    );
                }
                return Observed::Fault(doc.kind(), n);
            }
            Observed::Rejected
        }
    }
}

pub fn exercise(data: &[u8]) -> bool {
    let org = OrganizationId::new(ORG).expect("organization");
    if let Some(input) = data.strip_prefix(b"n") {
        return name(input, org);
    }
    let (fault, bytes) = data.strip_prefix(b"e").map_or((false, data), |v| (true, v));
    let path =
        format!("/account/v3/projects?organization_id={ORG}&page_size=2&project_ids={PROJECT}");
    let fields = [RequestHeader::accept(MediaType::JSON)];
    let expected = ExpectedRequest::new(Method::Get, RequestTarget::new(&path).expect("target"))
        .with_headers(RequestHeaders::new(&fields).expect("accept"));
    let Ok(body) = FixtureBody::new(bytes) else {
        return false;
    };
    let response = if fault {
        ResponseFixture::error(StatusCode::TOO_MANY_REQUESTS, body).expect("error status")
    } else {
        ResponseFixture::success(body)
    };
    let cases = [MockExchange::new(
        expected,
        response.with_content_type("application/json"),
    )];
    let first = attempt(0, &cases, org, fault);
    for mode in [1, 2] {
        assert_eq!(first, attempt(mode, &cases, org, fault));
    }
    attempt(3, &cases, org, fault);
    first != Observed::Rejected
}
