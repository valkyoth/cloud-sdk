use super::*;

const LOG: Format = Format::Otlp(Signal::Logs, Encoding::Json, Compression::Identity);

#[test]
fn ack_warning_partial_and_no_false_success() {
    let mut assignment = [0; 128];
    let mut host = [0; 128];
    let mut audience = [0; 512];
    let owner = owner(source(Signal::Logs, &mut assignment), &mut audience);
    let snapshot = valid(owner.snapshot(owner.scope(), clock().0));
    let mut fixture = Fixture::new(source(Signal::Logs, &mut host), LOG, LOGS);
    fixture.headers = JSON_MEDIA;
    for (body, expected) in [
        (
            br#"{"partialSuccess":{"rejectedLogRecords":"1","errorMessage":"private"}}"#.as_slice(),
            Acceptance::Partial { rejected: 1 },
        ),
        (
            br#"{"partialSuccess":{"rejectedLogRecords":2}}"#,
            Acceptance::Partial { rejected: 2 },
        ),
        (
            br#"{"partialSuccess":{"errorMessage":"private"}}"#,
            Acceptance::Warning,
        ),
        (br#"{"partialSuccess":{}}"#, Acceptance::Complete),
    ] {
        fixture.response = body;
        for mode in MODES {
            let receipt = valid(mode.run(&fixture, &snapshot));
            assert_eq!(receipt.acceptance, expected);
            assert_eq!(receipt.submitted, 2);
            assert!(!format!("{receipt:?}").contains("private"));
        }
    }
    for body in [
        br#"{"partialSuccess":{"rejectedLogRecords":"3"}}"#.as_slice(),
        br#"{"partialSuccess":{"rejectedLogRecords":-1}}"#,
        br#"{"partialSuccess":{"rejectedLogRecords":1.1}}"#,
        br#"{"partialSuccess":{"rejectedSpans":1}}"#,
        br#"{"partialSuccess":{"errorMessage":null}}"#,
        br#"{"partialSuccess":{},"partialSuccess":{}}"#,
        br#"{"status":"ok"}"#,
        b"",
        b"null",
        b"[]",
    ] {
        fixture.response = body;
        let failure = invalid(Mode::Send.run(&fixture, &snapshot));
        assert_eq!(*failure.error(), Error::Acknowledgment);
        assert_eq!(failure.observed_status(), Some(StatusCode::OK));
    }
    fixture.response = b"{}";
    for headers in [
        PB_MEDIA,
        &[],
        &[
            ("content-type", "application/json"),
            ("content-encoding", "gzip"),
        ],
        &[
            ("content-type", "application/json"),
            ("content-length", "20000000"),
        ],
        &[
            ("content-type", "application/json"),
            ("location", "https://example.invalid/"),
        ],
        &[
            ("content-type", "application/json"),
            ("content-range", "bytes 0-1/2"),
        ],
    ] {
        fixture.headers = headers;
        assert_eq!(
            *invalid(Mode::Local.run(&fixture, &snapshot)).error(),
            Error::Acknowledgment
        );
    }
    fixture.headers = &[];
    fixture.response = &[];
    fixture.status = 204;
    assert_eq!(
        valid(Mode::Blocking.run(&fixture, &snapshot)).acceptance,
        Acceptance::Acknowledged
    );
}

#[test]
fn binary_partial_and_malformed_acknowledgments() {
    let mut host = [0; 128];
    let mut audience = [0; 512];
    let source = source(Signal::Traces, &mut host);
    let credentials = owner(source, &mut audience);
    let token = valid(credentials.snapshot(credentials.scope(), clock().0));
    let mut fixture = Fixture::new(
        source,
        Format::Otlp(Signal::Traces, Encoding::Protobuf, Compression::Identity),
        TRACE_BIN,
    );
    fixture.headers = PB_MEDIA;
    for (bytes, expected) in [
        (&[10, 2, 8, 1][..], Acceptance::Partial { rejected: 1 }),
        (&[10, 3, 18, 1, 65], Acceptance::Warning),
        (&[10, 0], Acceptance::Complete),
    ] {
        fixture.response = bytes;
        assert_eq!(
            valid(Mode::Local.run(&fixture, &token)).acceptance,
            expected
        );
    }
    for bytes in [
        &[10, 2, 8, 2][..],
        &[10, 4, 8, 1, 8, 0],
        &[10, 0, 10, 0],
        &[10, 3, 18, 1, 255],
        &[10, 250, 255, 255, 255, 127],
        &[10, 2, 9, 1],
        &[10, 1, 8],
        &[8, 1],
    ] {
        fixture.response = bytes;
        assert_eq!(
            *invalid(Mode::Blocking.run(&fixture, &token)).error(),
            Error::Acknowledgment
        );
    }
}

#[test]
fn quota_auth_and_no_replay() {
    let mut host = [0; 128];
    let source = source(Signal::Logs, &mut host);
    for (status, reason) in [
        (260, Rejection::Blocked),
        (302, Rejection::Redirect),
        (400, Rejection::Invalid),
        (401, Rejection::Unauthenticated),
        (403, Rejection::Forbidden),
        (404, Rejection::NotFound),
        (413, Rejection::TooLarge),
        (415, Rejection::Unsupported),
        (429, Rejection::Quota),
        (503, Rejection::Unavailable),
        (418, Rejection::Other),
    ] {
        let mut audience = [0; 512];
        let credentials = owner(source, &mut audience);
        let token = valid(credentials.snapshot(credentials.scope(), clock().0));
        let mut fixture = Fixture::new(source, LOG, LOGS);
        fixture.status = status;
        fixture.headers = &[("retry-after", "15")];
        fixture.response = b"private message";
        let failure = invalid(Mode::Send.run(&fixture, &token));
        assert_eq!(failure.phase(), DeliveryPhase::ResponseStarted);
        assert_eq!(failure.observed_status(), StatusCode::new(status));
        assert_eq!(
            *failure.error(),
            Error::Rejected {
                reason,
                retry_after: Some(RetryAfter::Delay(DelaySeconds::new(15)))
            }
        );
        assert!(!format!("{failure:?}").contains("private"));
        assert_eq!(
            credentials
                .snapshot(credentials.scope(), clock().0)
                .is_err(),
            matches!(status, 401 | 403)
        );
        assert_eq!(fixture.sent.load(Ordering::Relaxed), 1);
    }
}

#[test]
fn incomplete_source_and_uncertain_delivery() {
    let mut host = [0; 128];
    let source = source(Signal::Logs, &mut host);
    let mut fixture = Fixture::new(source, LOG, LOGS);
    fixture.skip = true;
    fixture.headers = JSON_MEDIA;
    fixture.response = b"{}";
    for (failure, phase, retired) in [
        (None, DeliveryPhase::ResponseStarted, false),
        (
            Some(TransportFailure::not_sent(())),
            DeliveryPhase::NotSent,
            false,
        ),
        (
            Some(TransportFailure::possibly_sent(())),
            DeliveryPhase::PossiblySent,
            true,
        ),
        (
            Some(TransportFailure::response_started(())),
            DeliveryPhase::ResponseStarted,
            true,
        ),
        (
            Some(TransportFailure::response_started_with_status(
                valid(StatusCode::new(401).ok_or(())),
                (),
            )),
            DeliveryPhase::ResponseStarted,
            true,
        ),
        (
            Some(TransportFailure::response_started_with_status(
                valid(StatusCode::new(429).ok_or(())),
                (),
            )),
            DeliveryPhase::ResponseStarted,
            false,
        ),
    ] {
        let mut audience = [0; 512];
        let credentials = owner(source, &mut audience);
        let token = valid(credentials.snapshot(credentials.scope(), clock().0));
        fixture.failure = failure;
        let err = invalid(Mode::Blocking.run(&fixture, &token));
        assert_eq!(err.phase(), phase);
        if failure.is_none() {
            assert_eq!(*err.error(), Error::Acknowledgment);
        }
        assert_eq!(
            credentials
                .snapshot(credentials.scope(), clock().0)
                .is_err(),
            retired
        );
    }
    assert_eq!(fixture.sent.load(Ordering::Relaxed), 6);
}

#[test]
fn dropping_before_or_during_dispatch() {
    let mut host = [0; 128];
    let source = source(Signal::Logs, &mut host);
    let mut audience = [0; 512];
    let credentials = owner(source, &mut audience);
    let token = valid(credentials.snapshot(credentials.scope(), clock().0));
    let mut fixture = Fixture::new(source, LOG, LOGS);
    fixture.pause = Some(Pause::BeforeBody);
    let mut scratch = [7; 32];
    drop(fixture.call().execute_async(&token, clock, &mut scratch));
    assert_eq!(scratch, [0; 32]);
    assert_eq!(fixture.sent.load(Ordering::Relaxed), 0);
    {
        let mut future = pin!(
            fixture
                .call()
                .execute_local_async(&token, clock, &mut scratch)
        );
        assert!(
            future
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
        assert!(
            token
                .reserve_dispatch(credentials.scope(), clock().0)
                .is_err()
        );
    }
    assert_eq!(scratch, [0; 32]);
    assert_eq!(fixture.sent.load(Ordering::Relaxed), 1);
    assert!(
        credentials
            .snapshot(credentials.scope(), clock().0)
            .is_err()
    );
}

#[test]
fn remote_write_does_not_interpret_bounded_reply_text() {
    let mut host = [0; 128];
    let mut audience = [0; 512];
    let src = source(Signal::Metrics, &mut host);
    let credentials = owner(src, &mut audience);
    let snapshot = valid(credentials.snapshot(credentials.scope(), clock().0));
    let mut fixture = Fixture::new(src, Format::RemoteWrite, PROM_BIN);
    fixture.headers = &[("content-type", "text/plain")];
    fixture.response = b"non-authorizing future metadata";
    for status in [200, 202] {
        fixture.status = status;
        assert_eq!(
            valid(Mode::Blocking.run(&fixture, &snapshot)).acceptance,
            Acceptance::Acknowledged
        );
    }
    fixture.status = 204;
    assert_eq!(
        *invalid(Mode::Blocking.run(&fixture, &snapshot)).error(),
        Error::Acknowledgment
    );
    fixture.response = &[];
    assert_eq!(
        valid(Mode::Local.run(&fixture, &snapshot)).acceptance,
        Acceptance::Acknowledged
    );
}

#[test]
fn field_overflow_does_not_dispatch_or_truncate() {
    let mut host = [0; 128];
    let src = source(Signal::Logs, &mut host);
    let mut audience = [0; 512];
    let scope = valid(src.credential_scope(&mut audience));
    let mut field = vec![b'a'; MAX_HEADER_VALUE_BYTES.saturating_add(1)];
    let token = valid(ProductToken::from_mut_bytes(&mut field));
    assert!(field.iter().all(|b| *b == 0));
    let credentials = valid(Credentials::new(scope, token, None, clock().0));
    let snapshot = valid(credentials.snapshot(scope, clock().0));
    let fixture = Fixture::new(src, LOG, LOGS);
    for mode in MODES {
        let failure = invalid(mode.run(&fixture, &snapshot));
        assert_eq!(failure.phase(), DeliveryPhase::NotSent);
        assert_eq!(*failure.error(), Error::Limit);
    }
    assert_eq!(fixture.sent.load(Ordering::Relaxed), 0);
}
