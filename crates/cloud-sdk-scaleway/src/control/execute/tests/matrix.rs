use super::*;
use cloud_sdk::rate_limit::{DelaySeconds, RetryAfter};

const JSON: Option<&str> = Some("application/json; charset=utf-8");
const BINARY: Option<&str> = Some("application/octet-stream");

#[test]
fn all_risks_and_modes_preserve_status_and_scoped_header_evidence() {
    for mode in 0..3 {
        for risk in [
            Risk::Read,
            Risk::Mutation,
            Risk::Destructive,
            Risk::BillableRead,
            Risk::BillableMutation,
            Risk::BillableDestructive,
        ] {
            let mut fields = [0; 512];
            let mut retained = ResponseHeaders::new(&mut fields);
            header(&mut retained, "X-Total-Count", b"31");
            header(&mut retained, "Retry-After", b"7");
            header(&mut retained, "Link", b"</untrusted>; rel=next");
            header(&mut retained, "Location", b"/untrusted");
            header(&mut retained, "X-Request-ID", b"protected");
            let mut body = [1; 128];
            let mut headers = [1; 512];
            let request = call(risk, Success::Json200);
            let expected = if request.body.is_some() {
                WRITE_HEADERS
            } else {
                READ_HEADERS
            };
            {
                let fixture = fixture(StatusCode::OK, b"{}", JSON).with_headers(retained);
                let (response, delivery) =
                    dispatch(mode, request, expected, fixture, &mut body, &mut headers);
                let response = ok(response);
                assert_eq!(delivery, Delivery::Checked);
                assert_eq!(
                    response.metadata(),
                    Metadata {
                        status: StatusCode::OK,
                        total_count: Some(31),
                        retry_after: Some(RetryAfter::Delay(DelaySeconds::new(7))),
                    }
                );
                response.checked().with_headers(|h| {
                    assert!(h.get("link").is_some());
                    assert!(h.get("location").is_some());
                    assert!(h.get("x-request-id").is_none());
                });
                response.into_checked().with_borrowed(|view| {
                    assert_eq!(view.body(), b"{}");
                    view.with_request_id(|id| assert_eq!(id, Some(b"protected".as_slice())));
                });
            }
            assert!(body.iter().chain(&headers).all(|b| *b == 0));
        }
    }
}

#[test]
fn success_contracts_require_the_exact_body_shape_and_media() {
    use StatusCode as S;
    use Success::*;
    for (profile, status, bytes, media, valid) in [
        (Json200, S::OK, b"{}".as_slice(), JSON, true),
        (Json200, S::CREATED, b"{}", JSON, false),
        (Json201, S::CREATED, b"{}", JSON, true),
        (Json201, S::OK, b"{}", JSON, false),
        (Json2xx, S::OK, b"{}", JSON, true),
        (Json2xx, S::CREATED, b"{}", JSON, true),
        (Json2xx, S::NO_CONTENT, b"", None, false),
        (Json2xx, S::OK, b"{}", None, false),
        (Json2xx, S::OK, b"{}", BINARY, false),
        (Empty204, S::NO_CONTENT, b"", None, true),
        (Empty204, S::OK, b"", None, false),
        (Empty204, S::NO_CONTENT, b"{}", None, false),
        (Empty204, S::NO_CONTENT, b"", JSON, false),
        (Empty2xx, S::OK, b"", None, true),
        (Empty2xx, S::NO_CONTENT, b"", None, true),
        (Empty2xx, S::CREATED, b"", None, false),
        (Empty2xx, S::OK, b"unexpected", None, false),
        (Binary200, S::OK, b"\0\xff", BINARY, true),
        (Binary200, S::OK, b"", BINARY, true),
        (Binary200, S::OK, b"data", Some("text/plain"), true),
        (Binary200, S::OK, b"data", Some("text/html"), false),
        (Binary200, S::OK, b"data", None, false),
        (Binary200, S::OK, b"{}", JSON, false),
        (Binary200, S::CREATED, b"", BINARY, false),
    ] {
        let binary = [RequestHeader::accept(MediaType::TEXT_PLAIN)];
        let expected = if profile == Binary200 {
            binary.as_slice()
        } else {
            READ_HEADERS
        };
        let mut body = [2; 128];
        let mut headers = [2; 128];
        for mode in 0..3 {
            {
                let (result, delivery) = dispatch(
                    mode,
                    call(Risk::Read, profile),
                    expected,
                    fixture(status, bytes, media),
                    &mut body,
                    &mut headers,
                );
                assert_eq!(result.is_ok(), valid, "{profile:?} {status:?}");
                if valid {
                    let value = ok(result);
                    assert_eq!(value.metadata().status, status);
                    assert_eq!(delivery, Delivery::Checked);
                    value
                        .checked()
                        .with_borrowed(|view| assert_eq!(view.body(), bytes));
                } else {
                    assert_eq!(delivery, Delivery::Failed(DeliveryPhase::ResponseStarted));
                }
            }
            assert!(body.iter().chain(&headers).all(|b| *b == 0));
        }
    }
}

#[test]
fn zero_length_json_is_never_an_empty_success() {
    for (profile, status) in [
        (Success::Json200, StatusCode::OK),
        (Success::Json201, StatusCode::CREATED),
        (Success::Json2xx, StatusCode::OK),
        (Success::Json2xx, StatusCode::CREATED),
    ] {
        for mode in 0..3 {
            let mut body = [1; 64];
            let mut headers = [1; 128];
            let (response, delivery) = dispatch(
                mode,
                call(Risk::Mutation, profile),
                WRITE_HEADERS,
                fixture(status, b"", JSON),
                &mut body,
                &mut headers,
            );
            assert!(matches!(
                response.err().as_ref().and_then(ExecuteError::execution),
                Some(PreparedExecutionError::ResponsePolicy(
                    ResponsePolicyError::MissingBody
                ))
            ));
            assert_eq!(delivery, Delivery::Failed(DeliveryPhase::ResponseStarted));
        }
    }
}

#[test]
fn accepted_is_incomplete_in_every_mode_even_for_wildcard_successes() {
    use cloud_sdk::operation::PermitDisposition;
    for profile in [Success::Json2xx, Success::Empty2xx, Success::Empty204] {
        for mode in 0..3 {
            for risk in [Risk::Read, Risk::Mutation] {
                let expected = if risk == Risk::Read {
                    READ_HEADERS
                } else {
                    WRITE_HEADERS
                };
                let mut body = [1; 128];
                let mut headers = [1; 128];
                let (response, delivery) = dispatch(
                    mode,
                    call(risk, profile),
                    expected,
                    fixture(StatusCode::ACCEPTED, b"", None),
                    &mut body,
                    &mut headers,
                );
                let Some(error) = response.err() else {
                    unreachable!("pending was accepted")
                };
                assert!(error.is_pending());
                assert_eq!(error.status(), Some(StatusCode::ACCEPTED));
                assert!(error.provider().is_none());
                assert_eq!(delivery, Delivery::Failed(DeliveryPhase::ResponseStarted));
                if risk != Risk::Read {
                    let ExecuteError::Permit { execution, .. } = error else {
                        unreachable!("missing permit error")
                    };
                    assert!(matches!(
                        execution.disposition(),
                        PermitDisposition::PendingReconciliation(_)
                    ));
                }
                assert!(body.iter().chain(&headers).all(|b| *b == 0));
            }
        }
    }
}

#[test]
fn absent_empty_json_and_empty_binary_have_distinct_wire_headers() {
    let binary = [
        RequestHeader::accept(MediaType::JSON),
        RequestHeader::content_type(ok(ContentType::new("application/octet-stream"))),
    ];
    for mode in 0..3 {
        for (payload, octets, expected) in [
            (None, false, READ_HEADERS),
            (Some(b"".as_slice()), false, WRITE_HEADERS),
            (Some(b"".as_slice()), true, binary.as_slice()),
            (Some(b"\x00\xff".as_slice()), true, binary.as_slice()),
        ] {
            let mut request = call(Risk::Mutation, Success::Empty204);
            request.body = payload;
            request.method = Method::Patch;
            request.binary = octets;
            let mut body = [1; 128];
            let mut headers = [1; 128];
            let (response, delivery) = dispatch(
                mode,
                request,
                expected,
                fixture(StatusCode::NO_CONTENT, b"", None),
                &mut body,
                &mut headers,
            );
            drop(ok(response));
            assert_eq!(delivery, Delivery::Checked);
        }
    }
}
