use super::*;
use crate::control::execute::tests::ok;
use alloc::format;

#[test]
fn discriminators_are_exact_and_unknown_types_remain_inspectable() {
    use ErrorKind::*;
    for (name, expected) in [
        ("invalid_arguments", InvalidArguments),
        ("quotas_exceeded", QuotasExceeded),
        ("transient_state", TransientState),
        ("not_found", NotFound),
        ("locked", Locked),
        ("permissions_denied", PermissionsDenied),
        ("out_of_stock", OutOfStock),
        ("resource_expired", ResourceExpired),
        ("denied_authentication", DeniedAuthentication),
        ("precondition_failed", PreconditionFailed),
        ("unknown_resource", UnknownResource),
        ("invalid_request_error", InvalidRequest),
        ("Invalid_arguments", Other),
    ] {
        let payload = format!(r#"{{"type":"{name}","resource":"private","additional":true}}"#);
        let document = ok(ErrorDocument::decode(payload.as_bytes()));
        assert_eq!(document.kind(), expected);
        assert_eq!(
            ok(document.with_text(ErrorField::Type, |s| s == name)),
            Some(true)
        );
        assert_eq!(ok(document.with_text(ErrorField::Reason, str::len)), None);
        assert!(!format!("{document:?}").contains("private"));
    }
    let message = ok(ErrorDocument::decode(br#"{"message":"not_found"}"#));
    assert_eq!(message.kind(), MessageOnly);
    let expired = ok(ErrorDocument::decode(
        br#"{"type":"resource_expired","expired_since":"1970-01-01T00:00:02Z"}"#,
    ));
    assert_eq!(expired.expired_since().map(Timestamp::seconds), Some(2));
}

#[test]
fn typed_argument_permission_and_instance_details_are_visited_without_copies() {
    let mut count = 0;
    for body in [
        br#"{"type":"invalid_arguments","details":[{"argument_name":"a","reason":"required"},{"argument_name":"b","reason":"format","help_message":"hint"}]}"#.as_slice(),
        br#"{"type":"permissions_denied","details":[{"resource":"server","action":"write"}]}"#,
        br#"{"type":"invalid_request_error","fields":{"name":["short","empty"]}}"#,
    ] {
        let document = ok(ErrorDocument::decode(body));
        ok(document.visit_details(|detail| {
            count += 1;
            match detail {
                ErrorDetail::Argument { name: "a", reason: "required", help: None }
                | ErrorDetail::Argument { name: "b", reason: "format", help: Some("hint") }
                | ErrorDetail::Permission { resource: "server", action: "write" }
                | ErrorDetail::Field { name: "name", message: "short" | "empty" } => {}
                _ => unreachable!("wrong detail"),
            }
        }));
    }
    assert_eq!(count, 5);
}

#[test]
fn malformed_details_reject_the_complete_document() {
    for body in [
        b"{}".as_slice(),
        br#"{"message":""}"#,
        br#"{"type":null}"#,
        br#"{"type":""}"#,
        br#"{"type":"precondition_failed","help_message":true}"#,
        br#"{"type":"resource_expired","expired_since":"tomorrow"}"#,
        br#"{"type":"invalid_request_error","fields":{"field":"missing"}}"#,
        br#"{"type":"permissions_denied","details":[{"resource":"server"}]}"#,
        br#"{"type":"quotas_exceeded","details":[{"resource":"x","quota":4294967296,"current":1}]}"#,
        br#"{"type":"quotas_exceeded","details":[{"resource":"x","quota":"4","current":1}]}"#,
        br#"{"type":"invalid_arguments","details":[{"argument_name":"x","reason":"format"},{}]}"#,
        br#"{"type":"transient_state"} {}"#,
    ] {
        assert!(ErrorDocument::decode(body).is_err());
    }
}
