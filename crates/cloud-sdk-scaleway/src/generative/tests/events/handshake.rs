use super::*;

fn with_permit(req: Request<'_>, check: impl FnOnce(&mut Permit<'_>)) {
    let mut body = [0xa5; 8192];
    let mut work = Workspace::default();
    let prepared = ok(req.prepare(
        project(),
        GenerativePath::DefaultProject,
        LIMITS,
        &mut work,
        &mut body,
    ));
    let mut digest = [0; 32];
    let mut plan = ok(prepared.confirm(
        confirm(destination(), cost()),
        &mut [0; 16384],
        &mut digest,
        &FixtureDigest,
    ));
    let mut permit = ok(plan.authorize(at()));
    check(&mut permit);
    assert!(permit.begin(at()).is_err());
}

#[test]
fn only_checked_heads_are_published_even_when_quota_stops_the_gate() {
    for status in [200, 307, 401, 403, 429, 503] {
        let mut assignment = [0; 512];
        let credentials = owner(destination(), &mut assignment);
        let held = snapshot(&credentials, destination());
        let mut rate = gate();
        let trace = Trace::default();
        let mut exchange = Fixture::new(CHAT, b"private-data").exchange(&trace);
        let code = StatusCode::new(status).unwrap_or_else(|| unreachable!());
        exchange.status = code;
        if status == 200 {
            exchange.headers = &[("x-ratelimit-limit-tokens", b"1")];
        } else {
            exchange.headers = &[("retry-after", b"2")];
        }
        with_permit(Request::ChatStream(&chat()), |permit| {
            let mut decoder = [0xa5; 2560];
            let mut chunk = [0xa5; 16];
            let call = ok(permit.begin(at()));
            let result = call.open_blocking(
                exchange,
                &held,
                &Time,
                &mut rate,
                ok(StreamBuffers::new(
                    Buffers::new(&mut [0; 4096], &mut [0; 1024]),
                    FRAMING,
                    &mut decoder,
                    &mut chunk,
                )),
            );
            if status == 200 {
                drop(ok(result));
                assert_eq!(
                    rate.check(ok(rate_scope(project())), Time.monotonic()),
                    Err(crate::progress::ProgressError::InvalidHeader)
                );
                assert_eq!(permit.delivery(), Delivery::Checked);
            } else {
                let failure = result.err().unwrap_or_else(|| unreachable!());
                assert_eq!(failure.observed_status(), Some(code));
                assert_eq!(
                    permit.delivery(),
                    Delivery::Failed(DeliveryPhase::ResponseStarted)
                );
            }
            assert!(decoder.iter().chain(&chunk).all(|b| *b == 0));
        });
        if status == 429 {
            assert!(matches!(
                ok(rate.check(ok(rate_scope(project())), Time.monotonic())),
                GateDecision::Wait { .. }
            ));
        }
        assert_eq!(
            credentials.status().1,
            if status == 401 || status == 403 {
                CredentialAttemptStatus::Rejected
            } else {
                CredentialAttemptStatus::Open
            }
        );
        assert_eq!(trace.reads(), 0);
        assert_eq!(trace.drops(), 1);
    }
}

#[test]
fn cancellation_before_head_never_rearms_a_paid_attempt() {
    for poll in [false, true] {
        let mut assignment = [0; 512];
        let credentials = owner(destination(), &mut assignment);
        let held = snapshot(&credentials, destination());
        let mut rate = gate();
        let trace = Trace::default();
        let mut exchange = Fixture::new(RESPONSES, b"private-data").exchange(&trace);
        exchange.pending = true;
        with_permit(Request::ResponseStream(&responses()), |permit| {
            let mut decoder = [0xa5; 2560];
            let mut chunk = [0xa5; 16];
            let mut body = [0xa5; 4096];
            let mut headers = [0xa5; 1024];
            {
                let call = ok(permit.begin(at()));
                let buffers = ok(StreamBuffers::new(
                    Buffers::new(&mut body, &mut headers),
                    FRAMING,
                    &mut decoder,
                    &mut chunk,
                ));
                let mut open =
                    core::pin::pin!(call.open_async(exchange, &held, &Time, &mut rate, buffers));
                if poll {
                    assert!(
                        open.as_mut()
                            .poll(&mut Context::from_waker(Waker::noop()))
                            .is_pending()
                    );
                }
            }
            assert!(
                decoder
                    .iter()
                    .chain(&chunk)
                    .chain(&headers)
                    .chain(&body)
                    .all(|b| *b == 0)
            );
            assert_eq!(
                permit.delivery(),
                Delivery::Failed(DeliveryPhase::PossiblySent)
            );
        });
        assert_eq!(
            credentials.status().1,
            if poll {
                CredentialAttemptStatus::Rejected
            } else {
                CredentialAttemptStatus::Open
            }
        );
        assert_eq!(trace.reads(), 0);
        assert_eq!(trace.drops(), 1);
    }
}

#[test]
fn streaming_cannot_use_an_ordinary_executor_or_escape_budget_and_binding_checks() {
    let mut assignment = [0; 512];
    let held = snapshot(&owner(destination(), &mut assignment), destination());
    let mut rate = gate();
    let input = chat();
    let wire = Wire::new(Method::Post, CHAT, CHAT_REPLY);
    with_permit(Request::ChatStream(&input), |permit| {
        assert!(execute(ok(permit.begin(at())), &wire, &held, &mut rate, 0).is_err());
        assert_eq!(permit.delivery(), Delivery::Failed(DeliveryPhase::NotSent));
    });
    assert_eq!(wire.count(), 0);
    for failure in ["buffered", "origin", "budget", "capacity"] {
        let req = if failure == "buffered" {
            Request::Chat(&input)
        } else {
            Request::ChatStream(&input)
        };
        let trace = Trace::default();
        let mut exchange = Fixture::new(CHAT, b"private-data").exchange(&trace);
        if failure == "origin" {
            exchange.origin = ok(EndpointIdentity::new(
                EndpointScheme::Https,
                "other.example",
                443,
                "/",
            ));
        }
        let mut framing = FRAMING;
        if failure == "budget" {
            framing.max_stream_bytes = 4097;
        }
        let mut response = alloc::vec![0xa5;if failure=="capacity"{4095}else{4096}];
        with_permit(req, |permit| {
            let call = ok(permit.begin(at()));
            let Err(error) = ready(call.open_local(
                exchange,
                &held,
                &Time,
                &mut rate,
                ok(StreamBuffers::new(
                    Buffers::new(&mut response, &mut [0; 1024]),
                    framing,
                    &mut [0; 2560],
                    &mut [0; 16],
                )),
            )) else {
                unreachable!()
            };
            assert_eq!(error.phase(), DeliveryPhase::NotSent);
            assert_eq!(permit.delivery(), Delivery::Failed(DeliveryPhase::NotSent));
        });
        assert_eq!(trace.reads(), 0);
        assert!(response.iter().all(|b| *b == 0));
    }
    assert_eq!(rate.observations(), 0);
}

#[cfg(feature = "blocking-rustls")]
#[test]
fn native_blocking_api_is_compatible() {
    fn check<T: BlockingAuthorizedRawHttpExecutor + AuthorizedEventExchange>()
    where
        T::Error: DeliveryClassified,
        T::Source: BlockingStreamSource,
    {
    }
    check::<cloud_sdk_reqwest::blocking::BlockingEventExchange<'_>>();
}

#[cfg(feature = "async-rustls")]
#[test]
fn native_async_api_is_compatible() {
    fn check<T: AsyncAuthorizedRawHttpExecutor + AuthorizedEventExchange + Sync + Send>()
    where
        T::Error: DeliveryClassified,
        T::Source: AsyncStreamSource + Send,
    {
    }
    check::<cloud_sdk_reqwest::asynchronous::AsyncEventExchange<'_>>();
}
