use super::*;
#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
use crate::std as test_std;
use alloc::format;
use cloud_sdk::{
    Method,
    transport::{RequestTarget, StatusCode},
};
use cloud_sdk_testkit::{
    ExpectedRequest, FixtureBody, MockExchange, MockTransport, ResponseFixture,
};
use core::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

const LIST: &[u8] = br#"{"nodes":[{"ip":"2001:db8::1"},{"ip":"192.0.2.1"}],"total_count":2}"#;

fn ready<F: Future>(future: F) -> F::Output {
    let Poll::Ready(value) = pin!(future).poll(&mut Context::from_waker(Waker::noop())) else {
        unreachable!("mock future stalled")
    };
    value
}

fn ok<T, E: fmt::Debug>(v: Result<T, E>) -> T {
    v.unwrap_or_else(|e| unreachable!("fixture rejected: {e:?}"))
}

fn exchange(bytes: &[u8]) -> MockExchange<'_> {
    let request = ExpectedRequest::new(
        Method::Get,
        ok(RequestTarget::new("/edge-services/v1beta1/nodes")),
    );
    MockExchange::new(
        request,
        ResponseFixture::success(ok(FixtureBody::new(bytes))).with_content_type("application/json"),
    )
}

fn client<'a>(exchanges: &'a [MockExchange<'a>]) -> ControlClient<'a, MockTransport<'a>> {
    let dst = ok(Destination::control(
        ok(edge_route()),
        AccountScope::Unscoped,
    ));
    let transport = MockTransport::new(exchanges).with_endpoint(dst.identity());
    ok(ControlClient::with_trusted_transport(
        ok(edge_route()),
        AccountScope::Unscoped,
        transport,
    ))
}

#[test]
fn three_modes_return_the_same_typed_nodes_and_clear_storage() {
    let exchanges = [exchange(LIST), exchange(LIST), exchange(LIST)];
    let client = client(&exchanges);
    let mut body = [0xaa; 256];
    let mut headers = [0xaa; 256];
    let blocking = ok(client.list_edge_nodes(&mut body, &mut headers));
    assert_eq!(body, [0; 256]);
    assert_eq!(headers, [0; 256]);
    let send = client.list_edge_nodes_async(&mut body, &mut headers);
    fn require_send<T: Send>(_: &T) {}
    require_send(&send);
    let asynchronous = ok(ready(send));
    let local = ok(ready(client.list_edge_nodes_local(&mut body, &mut headers)));
    for nodes in [blocking, asynchronous, local] {
        assert_eq!(nodes.addresses().len(), 2);
        assert!(nodes.addresses().first().is_some_and(|ip| ip.is_ipv6()));
        assert!(nodes.addresses().last().is_some_and(|ip| ip.is_ipv4()));
        assert!(!format!("{nodes:?}").contains("db8"));
    }
    assert!(client.transport.is_complete());
    assert_eq!(body, [0; 256]);
    assert_eq!(headers, [0; 256]);
}

#[test]
fn invalid_documents_never_return_partial_results() {
    for doc in [
        r#"{"nodes":[]}"#,
        r#"{"total_count":0}"#,
        r#"{"nodes":[],"nodes":[],"total_count":0}"#,
        r#"{"nodes":[],"total_count":1}"#,
        r#"{"nodes":[],"total_count":"0"}"#,
        r#"{"nodes":[{}],"total_count":1}"#,
        r#"{"nodes":[{"ip":"bad"}],"total_count":1}"#,
        r#"{"nodes":[{"ip":"::","ip":"::"}],"total_count":1}"#,
        r#"{"nodes":[{"ip":"::"}],"total_count":1} []"#,
    ] {
        let cases = [exchange(doc.as_bytes())];
        let client = client(&cases);
        let mut body = [0xaa; 256];
        let mut headers = [0xaa; 256];
        let result = client.list_edge_nodes(&mut body, &mut headers);
        assert!(matches!(result, Err(ControlError::Document)));
        assert!(client.transport.is_complete());
        assert_eq!(body, [0; 256]);
        assert_eq!(headers, [0; 256]);
    }
}

#[test]
fn policy_precedes_decoding_and_disallows_retries() {
    let body = ok(FixtureBody::new(LIST));
    for response in [
        ResponseFixture::success(body),
        ResponseFixture::success(body).with_content_type("text/plain"),
        ok(ResponseFixture::error(
            ok(StatusCode::new(401).ok_or("status")),
            body,
        ))
        .with_content_type("application/json"),
    ] {
        let request = ExpectedRequest::new(
            Method::Get,
            ok(RequestTarget::new("/edge-services/v1beta1/nodes")),
        );
        let cases = [MockExchange::new(request, response)];
        let client = client(&cases);
        assert!(matches!(
            client.list_edge_nodes(&mut [0; 128], &mut [0; 128]),
            Err(ControlError::Execution(
                PreparedExecutionError::ResponsePolicy(_)
                    | PreparedExecutionError::UnexpectedStatus(_)
            ))
        ));
        assert!(client.transport.is_complete());
    }
}

#[test]
fn different_services_do_not_share_dispatch_on_the_same_host() {
    let cases = [exchange(LIST)];
    let edge = client(&cases);
    let service = ok(ControlPlane::new(
        cloud_sdk::service_id!("account"),
        crate::identity::ApiVersion::V3,
        crate::identity::Locality::Global,
        crate::identity::LocalityPolicy::Global,
    ));
    let other = ok(ControlClient::with_trusted_transport(
        service,
        AccountScope::Unscoped,
        edge.transport,
    ));
    assert!(matches!(
        other.list_edge_nodes(&mut [0; 128], &mut [0; 128]),
        Err(ControlError::Preparation)
    ));
    assert_eq!(other.transport.remaining(), 1);
    let ai = ok(Destination::generative(
        ok(crate::identity::ProjectId::new(
            "11111111-1111-4111-8111-111111111111",
        )),
        crate::endpoint::GenerativePath::Project,
    ));
    let substituted = MockTransport::new(&cases).with_endpoint(ai.identity());
    assert!(
        ControlClient::with_trusted_transport(
            ok(edge_route()),
            AccountScope::Unscoped,
            substituted
        )
        .is_err()
    );
}

#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
#[test]
fn official_clients_install_one_named_credential_with_shared_rotation() {
    use crate::credentials::XAuthToken;
    use core::time::Duration;
    let timeouts = ok(RequestTimeouts::new(
        Duration::from_secs(3),
        Duration::from_secs(2),
    ));
    let token = || {
        let mut bytes = *b"local-fixture-a";
        let installed = ok(XAuthToken::from_mut_bytes(&mut bytes));
        assert!(bytes.iter().all(|b| *b == 0));
        installed
    };
    macro_rules! exercise {
        ($method:ident) => {{
            let client = ok(ControlClient::$method(
                ok(edge_route()),
                AccountScope::Unscoped,
                token(),
                timeouts,
            ));
            let clone = client.clone();
            let credential = clone.transport.credential();
            assert!(
                credential
                    .header_name()
                    .as_str()
                    .eq_ignore_ascii_case("x-auth-token")
            );
            let held = ok(credential.snapshot());
            assert_eq!(held.generation().get(), 1);
            assert_eq!(client.destination().identity().host(), "api.scaleway.com");
            let mut value = *b"local-fixture-b";
            let replacement = ok(XAuthToken::from_mut_bytes(&mut value));
            let mut other = *b"local-fixture-c";
            let concurrent = ok(XAuthToken::from_mut_bytes(&mut other));
            let start = test_std::sync::Barrier::new(2);
            test_std::thread::scope(|threads| {
                let writer = threads.spawn(|| {
                    start.wait();
                    ok(clone.rotate_token(concurrent)).get()
                });
                start.wait();
                let generation = ok(client.rotate_token(replacement)).get();
                let mut updates = [generation, ok(writer.join())];
                updates.sort_unstable();
                assert_eq!(updates, [2, 3]);
            });
            assert_eq!(held.generation().get(), 1);
            assert_eq!(ok(credential.snapshot()).generation().get(), 3);
            assert_eq!(
                ok(client.transport.credential().snapshot())
                    .generation()
                    .get(),
                3
            );
            assert!(!format!("{clone:?} {credential:?}").contains("fixture"));
        }};
    }
    #[cfg(feature = "blocking-rustls")]
    exercise!(blocking);
    #[cfg(feature = "async-rustls")]
    exercise!(asynchronous);
}
