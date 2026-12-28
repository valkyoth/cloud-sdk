use super::*;

fn observed(profile: Profile, wire: Wire) -> bool {
    let mut body = [1; 128];
    let mut headers = [1; 512];
    let mut called = false;
    let result =
        prepared(profile).execute_blocking_observed(&wire, &mut body, &mut headers, |view| {
            assert_eq!(view.status(), wire.status);
            assert_eq!(view.body(), wire.body);
            assert!(view.headers().get("x-request-id").is_none());
            called = true;
        });
    assert!(
        matches!(result.err(), Some(PreparedExecutionError::UnexpectedStatus(s)) if s == wire.status)
    );
    assert!(body.iter().chain(&headers).all(|b| *b == 0));
    called
}

#[test]
fn malformed_media_unadmitted_headers_and_invalid_request_id_suppress_observation() {
    const INVALID: &[&[(&str, &[u8])]] = &[
        &[("content-type", b"text/html")],
        &[("content-type", b"malformed")],
        &[("content-type", b"application/json"), ("x-request-id", b"")],
        &[("content-type", b"application/json"), ("x-other", b"value")],
        &[
            ("content-type", b"application/json"),
            ("set-cookie", b"not-admitted"),
        ],
        &[],
    ];
    for fields in INVALID {
        let mut wire = Wire::new(503);
        wire.fields = fields;
        assert!(!observed(READ, wire));
    }
}

#[test]
fn status_class_limits_do_not_leak_between_success_and_error() {
    for (limit, admitted) in [
        (0, false),
        (FAILURE.len().saturating_sub(1), false),
        (FAILURE.len(), true),
        (128, true),
    ] {
        let profile = Profile {
            no_content: false,
            error_limit: limit,
            ..READ
        };
        assert_eq!(observed(profile, Wire::new(429)), admitted);
    }
    let head = Profile {
        method: Method::Head,
        ..READ
    };
    assert!(!observed(head, Wire::new(400)));
    let mut empty = Wire::new(400);
    empty.body = &[];
    assert!(observed(head, empty));
}

#[test]
fn optional_and_forbidden_media_remain_distinct() {
    let optional = Profile {
        error_media: ResponseMediaPolicy::Optional(&[MediaType::JSON]),
        ..READ
    };
    let mut no_media = Wire::new(401);
    no_media.fields = &[];
    assert!(observed(optional, no_media));
    let mut invalid = Wire::new(401);
    invalid.fields = &[("content-type", b"application/xml")];
    assert!(!observed(optional, invalid));
    let forbidden = Profile {
        no_content: false,
        error_media: ResponseMediaPolicy::Forbidden,
        error_limit: 0,
        ..READ
    };
    let mut no_body = Wire::new(403);
    no_body.body = &[];
    assert!(!observed(forbidden, no_body));
    let mut empty = Wire::new(403);
    empty.fields = &[("retry-after", b"4")];
    empty.body = &[];
    assert!(observed(forbidden, empty));
}

#[test]
fn informational_redirect_and_unexpected_success_are_never_error_evidence() {
    for code in [100, 101, 199, 200, 201, 299, 300, 302, 304, 399] {
        assert!(!observed(READ, Wire::new(code)));
    }
    let wire = Wire::new(204);
    let mut called = false;
    let mut body = [7; 128];
    let mut headers = [7; 512];
    let result =
        prepared(READ).execute_blocking_observed(&wire, &mut body, &mut headers, |_| called = true);
    assert!(matches!(
        result.err(),
        Some(PreparedExecutionError::ResponsePolicy(
            ResponsePolicyError::ForbiddenBody
        ))
    ));
    assert!(!called);
}
