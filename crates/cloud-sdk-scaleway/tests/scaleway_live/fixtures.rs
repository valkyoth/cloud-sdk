//! No socket, resolver or real credential. Exercise the same prepared, reviewed, typed path.

use super::{Check, probe};
use cloud_sdk::Method;
use cloud_sdk::authentication::{AuthenticatedRequest, BlockingAuthenticatedTransport};
use cloud_sdk::transport::{
    BoundTransport, EndpointIdentity, EndpointIdentityError, EndpointScheme, HeaderSensitivity,
    MediaType, RequestHeader, RequestHeaders, RequestTarget, ResponseHeaders, ResponseMetadata,
    ResponseWriter, StatusCode,
};
use cloud_sdk_scaleway::control::{ControlClient, edge_route};
use cloud_sdk_scaleway::identity::{AccountScope, OrganizationId, ProjectId};
use cloud_sdk_testkit::{
    ExpectedRequest, FixtureBody, MockError, MockExchange, MockTransport, ResponseFixture,
};
use std::cell::Cell;

const TARGET: &str = "/edge-services/v1beta1/nodes";
const JSON: &[u8] = br#"{"nodes":[{"ip":"192.0.2.18"},{"ip":"2001:db8::8"}],"total_count":2}"#;
const ID: &str = "11111111-1111-4111-8111-111111111111";

fn ok<T, E>(value: Result<T, E>) -> T {
    value.unwrap_or_else(|_| unreachable!("invalid offline fixture"))
}

fn identity() -> EndpointIdentity<'static> {
    ok(EndpointIdentity::new(
        EndpointScheme::Https,
        "api.scaleway.com",
        443,
        "/",
    ))
}

struct Counted<'a> {
    inner: &'a MockTransport<'a>,
    calls: &'a Cell<usize>,
    redirect: Option<StatusCode>,
}

impl BoundTransport for Counted<'_> {
    fn endpoint_identity(&self) -> Result<EndpointIdentity<'_>, EndpointIdentityError> {
        self.inner.endpoint_identity()
    }
}

impl BlockingAuthenticatedTransport for Counted<'_> {
    type Error = MockError;
    fn send_authenticated(
        &self,
        request: AuthenticatedRequest<'_, '_>,
        response: &mut ResponseWriter<'_>,
    ) -> Result<(), Self::Error> {
        self.calls.set(self.calls.get().saturating_add(1));
        if let Some(status) = self.redirect {
            let mut attempt = ok(response.begin_attempt());
            ok(ok(attempt.headers_mut()).try_push(
                "location",
                b"https://elsewhere.invalid/",
                HeaderSensitivity::Sensitive,
            ));
            ok(attempt.commit(status, 0, ResponseMetadata::EMPTY));
            Ok(())
        } else {
            self.inner.send_authenticated(request, response)
        }
    }
}

fn run(
    inner: &MockTransport<'_>,
    scope: AccountScope<'_>,
    redirect: Option<StatusCode>,
    attempts: usize,
) -> Check {
    let calls = Cell::new(0);
    let fake = Counted {
        inner,
        calls: &calls,
        redirect,
    };
    let client = ok(ControlClient::with_trusted_transport(
        ok(edge_route()),
        scope,
        fake,
    ));
    let result = probe::once(&client);
    assert_eq!(calls.get(), attempts);
    result
}

fn exchange(response: ResponseFixture<'_>, fits: bool) -> Check {
    let accept = [RequestHeader::accept(MediaType::JSON)];
    let request = ExpectedRequest::new(Method::Get, ok(RequestTarget::new(TARGET)))
        .with_headers(ok(RequestHeaders::new(&accept)));
    let cases = [MockExchange::new(request, response)];
    let mock = MockTransport::new(&cases).with_endpoint(identity());
    let result = run(&mock, AccountScope::Unscoped, None, 1);
    assert_eq!(mock.is_complete(), fits);
    result
}

fn json(body: &[u8]) -> ResponseFixture<'_> {
    ResponseFixture::success(ok(FixtureBody::new(body))).with_content_type("application/json")
}

fn with_header(name: &str, value: &[u8]) -> Check {
    let mut storage = [0; 128];
    let mut headers = ResponseHeaders::new(&mut storage);
    ok(headers.try_push(name, value, HeaderSensitivity::Sensitive));
    exchange(json(JSON).with_headers(headers), true)
}

#[test]
fn exact_unscoped_wire_and_fixture_comparison() -> Check {
    exchange(json(JSON), true)?;
    with_header("X-Total-Count", b"2")
}

#[test]
fn no_other_method_target_body_scope_or_origin() {
    for method in [
        Method::Head,
        Method::Post,
        Method::Put,
        Method::Patch,
        Method::Delete,
    ] {
        assert!(!probe::allowed(method, TARGET, None));
    }
    for path in [
        "/edge-services/v1beta1/nodes?project_id=example",
        "/edge-services/v1beta1/nodes/",
        "/edge-services/v1beta1/pipelines",
        "//elsewhere.invalid/",
        "/account/v3/projects",
    ] {
        assert!(!probe::allowed(Method::Get, path, None));
    }
    assert!(!probe::allowed(Method::Get, TARGET, Some(b"")));
    assert!(!probe::allowed(Method::Get, TARGET, Some(b"{}")));
    let mock = MockTransport::new(&[]).with_endpoint(identity());
    let project = ok(ProjectId::new(ID));
    let organization = ok(OrganizationId::new(ID));
    for scope in [
        AccountScope::Project(project),
        AccountScope::Organization(organization),
        AccountScope::OrganizationProject {
            project,
            organization,
        },
    ] {
        assert_eq!(run(&mock, scope, None, 0), Err(probe::POLICY));
    }
    for (scheme, host, port, path) in [
        (EndpointScheme::Http, "api.scaleway.com", 443, "/"),
        (EndpointScheme::Https, "elsewhere.invalid", 443, "/"),
        (EndpointScheme::Https, "api.scaleway.com", 8443, "/"),
        (EndpointScheme::Https, "api.scaleway.com", 443, "/prefix"),
    ] {
        let endpoint = ok(EndpointIdentity::new(scheme, host, port, path));
        let other = MockTransport::new(&[]).with_endpoint(endpoint);
        assert!(
            ControlClient::with_trusted_transport(ok(edge_route()), AccountScope::Unscoped, other)
                .is_err()
        );
    }
}

#[test]
fn another_public_catalog_cannot_use_the_same_origin() {
    use cloud_sdk_scaleway::control::{Operation, marketplace::v2::api::ListCategories};
    use cloud_sdk_scaleway::identity::Locality;

    let mock = MockTransport::new(&[]).with_endpoint(identity());
    let calls = Cell::new(0);
    let fake = Counted {
        inner: &mock,
        calls: &calls,
        redirect: None,
    };
    let client = ok(ControlClient::with_trusted_transport(
        ok(ListCategories::route(Locality::Global)),
        AccountScope::Unscoped,
        fake,
    ));
    assert_eq!(probe::once(&client), Err(probe::POLICY));
    assert_eq!(calls.get(), 0);
}

#[test]
fn redirect_auth_throttle_server_and_transport_failures_are_terminal() {
    let mock = MockTransport::new(&[]).with_endpoint(identity());
    assert_eq!(
        run(&mock, AccountScope::Unscoped, None, 1),
        Err(probe::FAILED)
    );
    for status in [301, 302, 303, 307, 308] {
        assert_eq!(
            run(&mock, AccountScope::Unscoped, StatusCode::new(status), 1),
            Err(probe::FAILED)
        );
    }
    for status in [401, 403, 404, 408, 429, 500, 503] {
        let code = StatusCode::new(status).unwrap_or_else(|| unreachable!());
        let reply = ok(ResponseFixture::error(
            code,
            ok(FixtureBody::new(br#"{"message":"must not escape"}"#)),
        ))
        .with_content_type("application/json");
        assert_eq!(exchange(reply, true), Err(probe::FAILED));
    }
    let accepted = ok(ResponseFixture::success_at(
        StatusCode::ACCEPTED,
        ok(FixtureBody::new(JSON)),
    ))
    .with_content_type("application/json");
    assert_eq!(exchange(accepted, true), Err(probe::FAILED));
}

#[test]
fn unexpected_or_oversize_payload_is_not_evidence() {
    for data in [
        "",
        "not json",
        "{}",
        r#"{"nodes":[],"total_count":0}"#,
        r#"{"nodes":[{"ip":"192.0.2.1"}],"total_count":2}"#,
        r#"{"nodes":[{"ip":"not-an-ip"}],"total_count":1}"#,
        r#"{"nodes":[{"ip":"192.0.2.1","private":"hidden"}],"total_count":1}"#,
        r#"{"nodes":[{"ip":"192.0.2.1"}],"total_count":1,"project_id":"hidden"}"#,
        r#"{"nodes":[{"ip":"192.0.2.1"}],"total_count":"1"}"#,
        r#"{"nodes":[{"ip":"192.0.2.1"}],"total_count":1,"total_count":1}"#,
    ] {
        assert_eq!(exchange(json(data.as_bytes()), true), Err(probe::FAILED));
    }
    assert_eq!(
        exchange(json(JSON).with_content_type("text/plain"), true),
        Err(probe::FAILED)
    );
    for (key, value) in [
        ("Retry-After", "1"),
        ("Retry-After", "invalid"),
        ("X-Total-Count", "3"),
        ("X-Total-Count", "-1"),
    ] {
        assert_eq!(with_header(key, value.as_bytes()), Err(probe::FAILED));
    }
}

#[test]
fn finite_byte_and_node_boundaries() -> Check {
    let mut body = JSON.to_vec();
    body.resize(524_288, b' ');
    exchange(json(&body), true)?;
    body.push(b' ');
    assert_eq!(exchange(json(&body), false), Err(probe::FAILED));
    for (count, expected) in [(4096, Ok(())), (4097, Err(probe::FAILED))] {
        let rows = (0..count)
            .map(|i| format!(r#"{{"ip":"2001:db8::{i:x}"}}"#))
            .collect::<Vec<_>>()
            .join(",");
        let nodes = format!(r#"{{"nodes":[{rows}],"total_count":{count}}}"#);
        assert_eq!(exchange(json(nodes.as_bytes()), true), expected);
    }
    Ok(())
}
