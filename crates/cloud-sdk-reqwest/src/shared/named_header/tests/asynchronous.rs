use super::*;
use crate::asynchronous::{AsyncNamedHeaderClient, AsyncNamedHeaderClientBuilder};

fn run(future: impl core::future::Future<Output = ()>) {
    let runtime = ok(tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build());
    runtime.block_on(future);
}

fn client(server: &TestServer, token: NamedHeaderToken, total: Duration) -> AsyncNamedHeaderClient {
    let endpoint = ok(HttpsEndpoint::local_http(&server.endpoint));
    let credential = credential(&endpoint, token);
    ok(
        AsyncNamedHeaderClientBuilder::new(endpoint, credential, agent(), timeouts(total))
            .build_for_loopback(),
    )
}

async fn send(client: AsyncNamedHeaderClient) -> Result<(), Failure> {
    let request = read(&client);
    let mut body = [0xa5; 128];
    let mut headers = [0xa5; 512];
    let future = request.execute_async(&client, &mut body, &mut headers);
    fn assert_send<T: Send>(_: &T) {}
    assert_send(&future);
    let result = future.await.map(|response| {
        assert_eq!(response.status(), StatusCode::OK);
        response.with_borrowed(|checked| assert_eq!(checked.body(), b"{}"));
    });
    assert_eq!(body, [0; 128]);
    assert_eq!(headers, [0; 512]);
    result
}

#[test]
fn send_overlaps_local_with_a_different_generation() {
    run(async {
        let server = ok(test_server::spawn_concurrent_pair("200 OK", b"{}"));
        let drops = Arc::new(AtomicUsize::new(0));
        let client = client(&server, observed(ORIGINAL, &drops), WAIT);
        let clone = client.clone();
        let first = tokio::spawn(send(clone));
        let server = ok(tokio::task::spawn_blocking(move || {
            assert_wire(&server, ORIGINAL);
            server
        })
        .await);
        assert!(!first.is_finished());
        let mut replacement = *b"Fixture-B.2";
        let next = ok(NamedHeaderToken::from_mut_bytes(&mut replacement));
        assert!(replacement.iter().all(|byte| *byte == 0));
        assert_eq!(ok(client.credential().rotate_token(next)).get(), 2);
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        let mut body = [0xa5; 128];
        let mut headers = [0xa5; 512];
        let checked = ok(read(&client)
            .execute_local_async(&client, &mut body, &mut headers)
            .await);
        checked.with_borrowed(|response| assert_eq!(response.body(), b"{}"));
        drop(checked);
        assert_eq!(body, [0; 128]);
        assert_eq!(headers, [0; 512]);
        assert_wire(&server, REPLACEMENT);
        ok(ok(first.await));
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    });
}

#[cfg(any(feature = "blocking-rustls", feature = "blocking-rustls-webpki-roots"))]
#[test]
fn shared_credential_spans_both_modes_without_mutating_the_prepared_headers() {
    use crate::blocking::BlockingNamedHeaderClientBuilder;

    let server = ok(test_server::spawn_concurrent_pair("200 OK", b"{}"));
    let endpoint = ok(HttpsEndpoint::local_http(&server.endpoint));
    let shared = credential(&endpoint, token(ORIGINAL));
    let blocking = ok(BlockingNamedHeaderClientBuilder::new(
        endpoint.clone(),
        shared.clone(),
        agent(),
        timeouts(WAIT),
    )
    .build_for_loopback());
    let asynchronous =
        ok(
            AsyncNamedHeaderClientBuilder::new(endpoint, shared, agent(), timeouts(WAIT))
                .build_for_loopback(),
        );
    let first = std::thread::spawn(move || {
        let endpoint = ok(blocking.endpoint_identity());
        let fields = [
            RequestHeader::accept(MediaType::JSON),
            ok(RequestHeader::new("x-page", "Next")),
        ];
        let original = target().with_headers(ok(RequestHeaders::new(&fields)));
        let request = prepared(endpoint, original, policy(endpoint));
        let mut body = [0; 128];
        let mut headers = [0; 512];
        drop(ok(request.execute_blocking(
            &blocking,
            &mut body,
            &mut headers,
        )));
        assert!(request.transport_request().headers().get(NAME).is_none());
        assert_eq!(ok(blocking.credential().snapshot()).generation().get(), 2);
    });
    let recorded = assert_wire(&server, ORIGINAL);
    let wire = ok(core::str::from_utf8(&recorded.bytes));
    assert!(wire.contains("accept: application/json\r\n"));
    assert!(wire.contains("x-page: Next\r\n"));
    ok(asynchronous.credential().rotate_token(token(REPLACEMENT)));
    run(async { ok(send(asynchronous).await) });
    assert_wire(&server, REPLACEMENT);
    ok(first.join());
}

#[test]
fn cancellation_clears_staging_and_releases_the_old_snapshot() {
    run(async {
        let server = ok(test_server::spawn_raw_split(
            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 8\r\n\r\npart",
            b"more",
            Duration::from_secs(1),
        ));
        let drops = Arc::new(AtomicUsize::new(0));
        let client = client(&server, observed(ORIGINAL, &drops), WAIT);
        let mut body = [0xa5; 128];
        let mut headers = [0xa5; 512];
        let request = read(&client);
        let pending = request.execute_async(&client, &mut body, &mut headers);
        let size = core::mem::size_of_val(&pending);
        assert!(size <= 8192, "named-header async state is {size} bytes");
        assert!(
            tokio::time::timeout(Duration::from_millis(250), pending)
                .await
                .is_err()
        );
        assert_wire(&server, ORIGINAL);
        assert_eq!(body, [0; 128]);
        assert_eq!(headers, [0; 512]);
        ok(client.credential().rotate_token(token(REPLACEMENT)));
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    });
}

#[test]
fn redirect_and_bearer_challenge_are_terminal_and_never_switch_schemes() {
    run(async {
        let (server, destination) = redirect();
        let first = client(&server, token(ORIGINAL), WAIT);
        assert!(
            matches!(send(first).await, Err(Failure::UnexpectedStatus(status)) if status.get() == 307)
        );
        assert_wire(&server, ORIGINAL);
        assert_no_connection(destination);
        let server = ok(test_server::spawn(
            "401 Unauthorized",
            &[("WWW-Authenticate", "Bearer")],
            ORIGINAL.as_bytes(),
            Duration::ZERO,
        ));
        let second = client(&server, token(ORIGINAL), WAIT);
        assert!(
            matches!(send(second).await, Err(Failure::UnexpectedStatus(status)) if status.get() == 401)
        );
        assert_wire(&server, ORIGINAL);
    });
}

#[test]
fn partial_response_timeout_remains_response_started_and_clears_storage() {
    run(async {
        for (first, status) in [
            ("HTTP/1.1 103 Early Hints\r\n\r\n", None),
            (
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 8\r\n\r\npart",
                Some(StatusCode::OK),
            ),
            (
                "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 8\r\n\r\npart",
                Some(StatusCode::TOO_MANY_REQUESTS),
            ),
        ] {
            let server = ok(test_server::spawn_raw_split(
                first.as_bytes(),
                b"more",
                Duration::from_secs(1),
            ));
            let drops = Arc::new(AtomicUsize::new(0));
            let client = client(
                &server,
                observed(ORIGINAL, &drops),
                Duration::from_millis(250),
            );
            let cause = TransportError::RawHttp(RawHttpError::TimedOut);
            let expected = match status {
                Some(status) => TransportFailure::response_started_with_status(status, cause),
                None => TransportFailure::response_started(cause),
            };
            assert_eq!(send(client).await, Err(Failure::Transport(expected)));
            assert_wire(&server, ORIGINAL);
            assert_eq!(drops.load(Ordering::SeqCst), 1);
        }
    });
}

#[test]
fn async_builder_and_local_attempt_fail_closed_before_network_io() {
    use cloud_sdk::authentication::{ScopeRequirement::*, ScopeValue};
    run(async {
        let server = ok(test_server::spawn("200 OK", &[], b"{}", Duration::ZERO));
        let endpoint = ok(HttpsEndpoint::local_http(&server.endpoint));
        let scope = ok(
            NamedHeaderCredentialScope::new(PROVIDER, SERVICE, endpoint.clone())
                .try_with_audience("private-audience"),
        );
        let cred = ok(NamedHeaderCredential::new(NAME, token(ORIGINAL), scope));
        let mismatched = AsyncNamedHeaderClientBuilder::new(
            https("https://control.example.test"),
            cred.clone(),
            agent(),
            timeouts(WAIT),
        );
        assert!(matches!(
            mismatched.build(),
            Err(BuildError::CredentialEndpointMismatch)
        ));
        let builder = AsyncNamedHeaderClientBuilder::new(endpoint, cred, agent(), timeouts(WAIT));
        let debug = format!("{builder:?}");
        assert!(debug.contains("[redacted]"));
        assert!(!debug.contains(ORIGINAL) && !debug.contains("private-audience"));
        let client = ok(builder.build_for_loopback());
        let actual = ok(client.endpoint_identity());
        let mut body = [0xa5; 128];
        let mut headers = [0xa5; 512];
        let authorized = AuthenticationScopePolicy::new(
            Required(PROVIDER),
            Required(SERVICE),
            Required(actual),
            Required(ok(ScopeValue::new("private-audience"))),
            Forbidden,
            Forbidden,
        );
        let fields = [ok(RequestHeader::new("x-auth-TOKEN", "caller"))];
        let duplicate = target().with_headers(ok(RequestHeaders::new(&fields)));
        for (request, expected) in [
            (read(&client), TransportError::AuthenticationScopeRejected),
            (
                prepared(actual, duplicate, authorized),
                TransportError::HeaderRejected,
            ),
        ] {
            body.fill(0xa5);
            headers.fill(0xa5);
            let result = request
                .execute_local_async(&client, &mut body, &mut headers)
                .await;
            assert_eq!(
                result.err(),
                Some(Failure::Transport(TransportFailure::not_sent(expected)))
            );
            assert_eq!(body, [0; 128]);
            assert_eq!(headers, [0; 512]);
        }
        let request = prepared(actual, target(), authorized);
        drop(ok(request
            .execute_async(&client, &mut body, &mut headers)
            .await));
        assert_wire(&server, ORIGINAL);
    });
}
