use super::*;
use crate::blocking::{BlockingNamedHeaderClient, BlockingNamedHeaderClientBuilder};

fn client(
    server: &TestServer,
    token: NamedHeaderToken,
    total: Duration,
) -> BlockingNamedHeaderClient {
    let endpoint = ok(HttpsEndpoint::local_http(&server.endpoint));
    let credential = credential(&endpoint, token);
    ok(
        BlockingNamedHeaderClientBuilder::new(endpoint, credential, agent(), timeouts(total))
            .build_for_loopback(),
    )
}

fn execute(
    client: &BlockingNamedHeaderClient,
    request: PreparedRequest<'_>,
) -> Result<(), Failure> {
    let mut body = [0xa5; 128];
    let mut headers = [0xa5; 512];
    let result = request
        .execute_blocking(client, &mut body, &mut headers)
        .map(|response| {
            assert_eq!(response.status(), StatusCode::OK);
            response.with_borrowed(|checked| assert_eq!(checked.body(), b"{}"));
        });
    assert_eq!(body, [0; 128]);
    assert_eq!(headers, [0; 512]);
    result
}

#[test]
fn concurrently_rotated_clones_inject_one_exact_value_each() {
    fn shared<T: Send + Sync + Clone>() {}
    shared::<BlockingNamedHeaderClient>();
    let server = ok(test_server::spawn_concurrent_pair("200 OK", b"{}"));
    let drops = Arc::new(AtomicUsize::new(0));
    let client = client(&server, observed(ORIGINAL, &drops), WAIT);
    let clone = client.clone();
    let first = std::thread::spawn(move || execute(&clone, read(&clone)));
    assert_wire(&server, ORIGINAL);
    assert!(!first.is_finished());
    assert_eq!(
        ok(client.credential().rotate_token(token(REPLACEMENT))).get(),
        2
    );
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    ok(execute(&client, read(&client)));
    assert_wire(&server, REPLACEMENT);
    ok(ok(first.join()));
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn builder_and_prepared_policies_bind_the_exact_endpoint() {
    let configured = https("https://control.example.test/v1");
    let credential = credential(&configured, token(ORIGINAL));
    for other in [
        "https://other.example.test/v1",
        "https://control.example.test:8443/v1",
        "https://control.example.test/v2",
    ] {
        let other = https(other);
        let builder = BlockingNamedHeaderClientBuilder::new(
            other,
            credential.clone(),
            agent(),
            timeouts(WAIT),
        );
        assert!(matches!(
            builder.build(),
            Err(BuildError::CredentialEndpointMismatch)
        ));
    }
    let server = ok(test_server::spawn("200 OK", &[], b"{}", Duration::ZERO));
    let client = client(&server, token(ORIGINAL), WAIT);
    let actual = ok(client.endpoint_identity());
    let wrong = ok(configured.identity());
    assert_eq!(
        execute(&client, prepared(wrong, target(), policy(wrong))),
        Err(Failure::EndpointMismatch)
    );
    assert_eq!(
        execute(&client, prepared(actual, target(), policy(wrong))),
        Err(Failure::Transport(TransportFailure::not_sent(
            TransportError::AuthenticationEndpointMismatch
        )))
    );
    let downgraded = AuthenticationScopePolicy::new(
        ScopeRequirement::Optional(PROVIDER),
        ScopeRequirement::Required(SERVICE),
        ScopeRequirement::Required(actual),
        ScopeRequirement::Forbidden,
        ScopeRequirement::Forbidden,
        ScopeRequirement::Forbidden,
    );
    assert_eq!(
        execute(&client, prepared(actual, target(), downgraded)),
        Err(Failure::Transport(TransportFailure::not_sent(
            TransportError::AuthenticationScopeRejected
        )))
    );
    // The listener must still be waiting for its one expected request.
    ok(execute(&client, read(&client)));
    assert_wire(&server, ORIGINAL);
}

#[test]
fn duplicates_and_aggregate_overflow_never_reach_the_socket() {
    let server = ok(test_server::spawn("200 OK", &[], b"{}", Duration::ZERO));
    let client = client(&server, token(ORIGINAL), WAIT);
    let actual = ok(client.endpoint_identity());
    let rejected = |fields: &[RequestHeader<'_>]| {
        let request = target().with_headers(ok(RequestHeaders::new(fields)));
        assert_eq!(
            execute(&client, prepared(actual, request, policy(actual))),
            Err(Failure::Transport(TransportFailure::not_sent(
                TransportError::HeaderRejected
            )))
        );
    };
    for name in [NAME, "x-AUTH-token", "x_auth_token", "X-Auth_Token"] {
        rejected(&[ok(RequestHeader::new(name, "caller"))]);
        rejected(&[ok(RequestHeader::sensitive(name, "caller"))]);
    }
    let value = "v".repeat(1016);
    let large = ["one", "two", "tri", "for", "fiv", "six", "sev", "ate"]
        .map(|name| ok(RequestHeader::new(name, &value)));
    rejected(&large);
    let names = core::array::from_fn::<_, MAX_REQUEST_HEADERS, _>(|i| format!("h{i}"));
    let full = names
        .each_ref()
        .map(|name| ok(RequestHeader::new(name, "a")));
    rejected(&full);
    ok(execute(&client, read(&client)));
    assert_wire(&server, ORIGINAL);
}

#[test]
fn timeout_and_truncated_body_clear_storage_and_release_snapshots() {
    let server = ok(test_server::spawn(
        "200 OK",
        &[],
        b"{}",
        Duration::from_secs(1),
    ));
    let drops = Arc::new(AtomicUsize::new(0));
    let first = client(
        &server,
        observed(ORIGINAL, &drops),
        Duration::from_millis(250),
    );
    assert_eq!(
        execute(&first, read(&first)),
        Err(Failure::Transport(TransportFailure::possibly_sent(
            TransportError::RawHttp(RawHttpError::TimedOut)
        )))
    );
    assert_wire(&server, ORIGINAL);
    drop(first);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    let server = ok(test_server::spawn_raw_response(
        b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 50\r\n\r\npartial",
    ));
    let second = client(&server, observed(REPLACEMENT, &drops), WAIT);
    assert_eq!(
        execute(&second, read(&second)),
        Err(Failure::Transport(
            TransportFailure::response_started_with_status(
                StatusCode::OK,
                TransportError::RawHttp(RawHttpError::ResponseReadFailed)
            )
        ))
    );
    assert_wire(&server, REPLACEMENT);
    drop(second);
    assert_eq!(drops.load(Ordering::SeqCst), 2);
}

#[test]
fn redirect_never_opens_a_second_connection_or_carries_credentials() {
    let (server, destination) = redirect();
    let client = client(&server, token(ORIGINAL), WAIT);
    assert!(matches!(execute(&client, read(&client)),
        Err(Failure::UnexpectedStatus(status)) if status.get() == 307));
    assert_wire(&server, ORIGINAL);
    assert_no_connection(destination);
}
