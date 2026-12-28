use super::*;
use crate::progress::ProgressError;
use crate::wire::CodecError;
use alloc::{format, vec};
use cloud_sdk::rate_limit::{DelaySeconds, RetryAfter, RetryAfterError};

const JSON: Option<&str> = Some("application/json");
const BUSY: StatusCode = StatusCode::TOO_MANY_REQUESTS;
const ERROR: &[u8] = br#"{"type":"quotas_exceeded","message":"private","details":[{"resource":"servers","quota":10,"current":11}]}"#;

fn observe(
    mode: u8,
    risk: Risk,
    bytes: &[u8],
    media: Option<&str>,
    retry: &[u8],
) -> ExecuteError<MockError> {
    let mut fields = [0; 256];
    let mut retained = ResponseHeaders::new(&mut fields);
    header(&mut retained, "Retry-After", retry);
    header(&mut retained, "X-Request-ID", b"private-id");
    let response = fixture(BUSY, bytes, media).with_headers(retained);
    let mut body = [1; 256];
    let mut headers = [1; 256];
    let expected = if risk == Risk::Read {
        READ_HEADERS
    } else {
        WRITE_HEADERS
    };
    let (result, delivery) = dispatch(
        mode,
        call(risk, Success::Empty204),
        expected,
        response,
        &mut body,
        &mut headers,
    );
    let Some(error) = result.err() else {
        unreachable!("failure accepted")
    };
    assert_eq!(error.status(), Some(BUSY));
    assert!(!error.is_pending());
    assert_eq!(delivery, Delivery::Failed(DeliveryPhase::ResponseStarted));
    assert_eq!(error.delivery_phase(), DeliveryPhase::ResponseStarted);
    assert!(matches!(
        error.execution(),
        Some(PreparedExecutionError::UnexpectedStatus(BUSY))
    ));
    assert!(body.iter().chain(&headers).all(|b| *b == 0));
    error
}

#[test]
fn allocation_failure_preserves_http_evidence_without_a_partial_error_document() {
    for mode in 0..3 {
        let error = crate::allocation::Site::Json
            .fail_after(1, || observe(mode, Risk::Read, ERROR, JSON, b"3"));
        let Some(provider) = error.provider() else {
            unreachable!("HTTP evidence lost")
        };
        assert_eq!(provider.status(), BUSY);
        assert_eq!(
            provider.retry_after(),
            Ok(Some(RetryAfter::Delay(DelaySeconds::new(3))))
        );
        assert!(provider.request_id_present());
        assert_eq!(
            provider.document().err(),
            Some(ErrorBodyError::Document(CodecError::Allocation))
        );
        assert_eq!(provider.kind(), None);
        assert!(!format!("{error:?}").contains("private"));
    }
}

#[test]
fn admitted_provider_evidence_survives_storage_cleanup_in_all_modes() {
    for mode in 0..3 {
        for risk in [Risk::Read, Risk::BillableDestructive] {
            let error = observe(mode, risk, ERROR, JSON, b"3");
            let Some(provider) = error.provider() else {
                unreachable!("missing provider error")
            };
            assert_eq!(provider.kind(), Some(ErrorKind::QuotasExceeded));
            assert_eq!(provider.status(), BUSY);
            assert_eq!(
                provider.retry_after(),
                Ok(Some(RetryAfter::Delay(DelaySeconds::new(3))))
            );
            assert!(provider.request_id_present());
            let Some(doc) = ok(provider.document()) else {
                unreachable!("missing quota details")
            };
            assert_eq!(
                ok(doc.with_text(ErrorField::Message, |s| s == "private")),
                Some(true)
            );
            let mut visits = 0;
            ok(doc.visit_details(|detail| {
                let ErrorDetail::Quota {
                    resource,
                    quota,
                    current,
                } = detail
                else {
                    unreachable!("wrong detail type")
                };
                visits += 1;
                assert_eq!((resource, quota, current), ("servers", 10, 11));
            }));
            assert_eq!(visits, 1);
            let debug = format!("{provider:?} {doc:?} {error:?} {error}");
            assert!(!debug.contains("private"));
            assert!(!debug.contains("servers"));
        }
    }
}

#[test]
fn missing_json_malformed_envelopes_and_rate_fields_remain_independent() {
    for mode in 0..3 {
        for (body, media, expected) in [
            (b"".as_slice(), None, None),
            (ERROR, None, Some(ErrorBodyError::MissingMedia)),
            (
                br#"{"type":"x","ty\u0070e":"y"}"#,
                JSON,
                Some(ErrorBodyError::Document(CodecError::Duplicate)),
            ),
            (
                b"null",
                JSON,
                Some(ErrorBodyError::Document(CodecError::InvalidJson)),
            ),
        ] {
            let error = observe(mode, Risk::Mutation, body, media, b"0");
            let Some(provider) = error.provider() else {
                unreachable!("missing rate metadata")
            };
            assert_eq!(provider.kind(), None);
            assert_eq!(provider.document().err(), expected);
            assert_eq!(
                provider.retry_after(),
                Ok(Some(RetryAfter::Delay(DelaySeconds::new(0))))
            );
        }
        let error = observe(mode, Risk::Read, ERROR, JSON, b"bad");
        let Some(provider) = error.provider() else {
            unreachable!("missing quota metadata")
        };
        assert_eq!(provider.retry_after(), Err(RetryAfterError::InvalidSyntax));
        assert_eq!(provider.kind(), Some(ErrorKind::QuotasExceeded));
        let invalid = observe(mode, Risk::Mutation, ERROR, Some("text/plain"), b"0");
        assert!(invalid.provider().is_none());
    }
}

#[test]
fn larger_success_budget_does_not_authorize_oversized_failure() {
    let bytes = vec![b'x'; MAX_ERROR_BYTES + 1];
    let mut body = vec![1; bytes.len()];
    let mut headers = [1; 128];
    let (result, _) = dispatch(
        0,
        call(Risk::Read, Success::Json200),
        READ_HEADERS,
        fixture(BUSY, &bytes, JSON),
        &mut body,
        &mut headers,
    );
    let Some(error) = result.err() else {
        unreachable!("oversized response accepted")
    };
    assert!(error.provider().is_none());
    assert_eq!(error.status(), Some(BUSY));
    assert!(body.iter().chain(&headers).all(|b| *b == 0));
}

#[test]
fn malformed_success_metadata_is_not_a_usable_response() {
    for mode in 0..3 {
        for (name, value, expected) in [
            (
                "X-Total-Count",
                b"+1".as_slice(),
                ProgressError::InvalidHeader,
            ),
            (
                "X-Total-Count",
                b"18446744073709551616",
                ProgressError::InvalidHeader,
            ),
            (
                "Retry-After",
                b"bad",
                ProgressError::RetryAfter(RetryAfterError::InvalidSyntax),
            ),
        ] {
            let mut fields = [0; 128];
            let mut retained = ResponseHeaders::new(&mut fields);
            header(&mut retained, name, value);
            let mut body = [1; 128];
            let mut headers = [1; 128];
            let (response, delivery) = dispatch(
                mode,
                call(Risk::Mutation, Success::Json200),
                WRITE_HEADERS,
                fixture(StatusCode::OK, b"{}", JSON).with_headers(retained),
                &mut body,
                &mut headers,
            );
            let Some(error) = response.err() else {
                unreachable!("malformed metadata accepted")
            };
            assert_eq!(error.status(), Some(StatusCode::OK));
            assert_eq!(delivery, Delivery::Failed(DeliveryPhase::ResponseStarted));
            assert!(matches!(error, ExecuteError::Metadata { error, .. } if error == expected));
            assert!(body.iter().chain(&headers).all(|b| *b == 0));
        }
    }
}
