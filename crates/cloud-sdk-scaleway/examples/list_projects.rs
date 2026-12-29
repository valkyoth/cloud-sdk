//! List projects using a local mock. No API key, account or network is needed.

use cloud_sdk::{
    Method,
    transport::{MediaType, RequestHeader, RequestHeaders, RequestTarget},
};
use cloud_sdk_scaleway::{
    control::{
        ControlClient, Intent, Operation,
        account::v3::project::{ListProjects, ListProjectsResponse},
        execute::WallClockTimestamp,
    },
    endpoint::Destination,
    identity::{AccountScope, Locality, OrganizationId},
};
use cloud_sdk_testkit::{
    ExpectedRequest, FixtureBody, MockExchange, MockTransport, ResponseFixture,
};

const ORG: &str = "22222222-2222-4222-8222-222222222222";
const PAGE: &[u8] = br#"{
    "projects": [{
        "id": "11111111-1111-4111-8111-111111111111",
        "organization_id": "22222222-2222-4222-8222-222222222222",
        "name": "Example"
    }],
    "total_count": 1
}"#;

fn main() -> Result<(), Box<dyn core::error::Error>> {
    let route = ListProjects::route(Locality::Global)?;
    let scope = AccountScope::Organization(OrganizationId::new(ORG)?);
    let origin = Destination::control(route, scope)?;

    // The testkit checks the method, encoded filter and headers before replying.
    let path = format!("/account/v3/projects?organization_id={ORG}&page_size=25");
    let accept = [RequestHeader::accept(MediaType::JSON)];
    let expected = ExpectedRequest::new(Method::Get, RequestTarget::new(&path)?)
        .with_headers(RequestHeaders::new(&accept)?);
    let response =
        ResponseFixture::success(FixtureBody::new(PAGE)?).with_content_type("application/json");
    let exchanges = [MockExchange::new(expected, response)];
    let mock = MockTransport::new(&exchanges).with_endpoint(origin.identity());
    let client = ControlClient::with_trusted_transport(route, scope, mock)?;

    let request = ListProjects::request(ORG)?.with(ListProjects::PAGE_SIZE, 25)?;
    let page = client.read_blocking(
        &request,
        Intent::default(),
        WallClockTimestamp::new(0),
        &mut [0; 4096],
        &mut [0; 8192],
    )?;
    let projects = page
        .data()?
        .get(ListProjectsResponse::PROJECTS)?
        .required()?;
    assert_eq!(projects.iter().len(), 1);
    println!("Projects on the sample page: {}", projects.iter().len());
    Ok(())
}
