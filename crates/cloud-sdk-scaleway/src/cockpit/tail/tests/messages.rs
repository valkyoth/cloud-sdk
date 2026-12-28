use super::*;

fn invalid(bytes: &[u8], expected: Option<Error>) {
    let mut host = [0; 253];
    let mut audience = [0; 256];
    let owner = owner(&mut host, &mut audience);
    for mode in 0..3 {
        let mut session = session(&owner);
        let mut target = [5; 512];
        let steps = [Step::Bytes(bytes)];
        let mock = Mock::new(&steps);
        let result = run(mode, permit(&mut session, &mut target), &mock, |_| {
            unreachable!("unchecked event")
        });
        assert!(result.is_err());
        if let Some(error) = expected {
            assert_eq!(result, Err(error));
        }
        let record = report(&session);
        assert!(record.needs_reconciliation());
        assert_eq!(record.progress.checked, 0);
        assert_eq!(record.progress.accepted, 0);
        mock.counts(1, 1, 1, 1);
        cleared(&target);
    }
}

#[test]
fn malformed_messages_are_atomic() {
    for bad in [
        "",
        "{}",
        "[]",
        "true",
        r#"{"streams":[]}"#,
        r#"{"streams":[],"error":"failed"}"#,
        r#"{"streams":[],"streams":[]}"#,
        r#"{"streams":[],"dropped_entries":[null]}"#,
        r#"{"streams":[{"stream":{},"values":[]}]}"#,
        &format!("{MESSAGE} trailing"),
        &MESSAGE.replace("1699999990999999999", "bad"),
        &MESSAGE.replace("1699999990123456789", "1699999990123456788"),
        &MESSAGE.replace("1699999990123456789", "1.7e18"),
        &MESSAGE.replace("1700000000000000001", "9223372036854775808"),
        &MESSAGE.replace(r#""app":"api""#, r#""app":"api","\u0061pp":"x""#),
        &MESSAGE.replace(r#""two""#, "null"),
        &MESSAGE.replace(r#""two""#, r#""two",{}"#),
        &MESSAGE.replace("dropped_entries", "ignored_drops"),
    ] {
        invalid(bad.as_bytes(), None);
    }
    invalid(&[0xff], None);
}

#[test]
fn validate_each_label_and_line_and_never_partially_emit_over_budget() {
    let labels = (0..16)
        .map(|i| format!(r#""a{i}":"ok""#))
        .collect::<alloc::vec::Vec<String>>()
        .join(",");
    invalid(
        MESSAGE.replace(r#""app":"api""#, &labels).as_bytes(),
        Some(Error::Limit),
    );
    invalid(
        MESSAGE.replace("app", "bad-label").as_bytes(),
        Some(Error::Message),
    );
    let mut storage = [0; 512];
    let limits = Limits {
        message_bytes: 524_288,
        wire_bytes: 1_048_576,
        ..LIMITS
    };
    let req = ok(QUERY.prepare(logs(), limits, &mut storage));
    for body in [
        MESSAGE.replace("api", &"x".repeat(2049)),
        SIMPLE.replace("ok", &"x".repeat(262_145)),
    ] {
        assert_eq!(
            req.decode(body.as_bytes(), Progress::default()).err(),
            Some(Error::Limit)
        );
    }
    let body = SIMPLE.replace("ok", &"x".repeat(262_144));
    assert_eq!(ok(req.decode(body.as_bytes(), Progress::default())).1, 1);
    drop(req);
    let mut host = [0; 253];
    let mut audience = [0; 256];
    let owner = owner(&mut host, &mut audience);
    for mode in 0..3 {
        let mut session = session(&owner);
        let mock = Mock::new(&[Step::Text(MESSAGE), Step::Text(MESSAGE)]);
        assert_eq!(
            run(mode, permit(&mut session, &mut storage), &mock, visit),
            Err(Error::Limit)
        );
        let p = report(&session).progress;
        assert_eq!(
            (p.received, p.checked, p.lines, p.reported_drops),
            (2, 1, 3, 1)
        );
        mock.counts(1, 1, 2, 1);
    }
}
