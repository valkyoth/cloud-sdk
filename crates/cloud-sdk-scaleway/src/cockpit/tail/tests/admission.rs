use super::*;

#[test]
fn source_and_actual_origin_include_tenant_region_and_kind() {
    let foreign = ok(ProjectId::new(OTHER));
    assert_eq!(LogSource::new(source(), foreign), Err(Error::Scope));
    let metrics = ok(Source::new(
        project(),
        Region::FrPar,
        CockpitKind::Metrics,
        ok(ResourceId::new(SOURCE)),
    ));
    assert_eq!(LogSource::new(metrics, project()), Err(Error::Scope));
    let mut host = [0; 253];
    assert_eq!(ok(logs().endpoint(&mut host)), endpoint());
    assert!(!format!("{:?}", endpoint()).contains(SOURCE));
    for (scheme, host, port, path) in [
        ("ws", HOST, 443, "/"),
        ("https", HOST, 443, "/"),
        ("wss", HOST, 80, "/"),
        ("wss", HOST, 443, "/base"),
        ("wss", "logs.cockpit.fr-par.scw.cloud", 443, "/"),
        ("wss", &format!("{HOST}.invalid"), 443, "/"),
        ("wss", &format!("user@{HOST}"), 443, "/"),
        ("wss", &HOST.replace("fr-par", "nl-ams"), 443, "/"),
        ("wss", &HOST.replace(SOURCE, OTHER), 443, "/"),
    ] {
        assert_eq!(
            Endpoint::verify(logs(), scheme, host, port, path),
            Err(Error::Scope)
        );
    }
    let mut audience = [0; 256];
    let owner = owner(&mut host, &mut audience);
    assert_eq!(
        Session::new(logs(), Grant::LogsRules, &owner, now().monotonic, 0).err(),
        Some(Error::Permission)
    );
    assert!(matches!(
        Session::new(
            other_endpoint().source(),
            Grant::ReadLogs,
            &owner,
            now().monotonic,
            0
        ),
        Err(Error::Credential(_))
    ));
}

#[test]
fn request_validation_clears_all_target_storage() {
    let mut buf = [9; 512];
    for query in [
        Query { query: "", ..QUERY },
        Query {
            query: " \r\n",
            ..QUERY
        },
        Query {
            query: "x\0",
            ..QUERY
        },
        Query {
            query: "x#y",
            ..QUERY
        },
        Query {
            query: "x\\y",
            ..QUERY
        },
        Query {
            delay_for: 6,
            ..QUERY
        },
        Query {
            start: u64::MAX,
            ..QUERY
        },
    ] {
        buf.fill(9);
        assert_eq!(
            query.prepare(logs(), LIMITS, &mut buf).err(),
            Some(Error::Input)
        );
        cleared(&buf);
    }
    for query in [
        Query { limit: 0, ..QUERY },
        Query { limit: 7, ..QUERY },
        Query {
            query: &"a".repeat(4097),
            ..QUERY
        },
        Query {
            query: &"?".repeat(3000),
            ..QUERY
        },
    ] {
        buf.fill(9);
        assert_eq!(
            query.prepare(logs(), LIMITS, &mut buf).err(),
            Some(Error::Limit)
        );
        cleared(&buf);
    }
    for limits in [
        Limits {
            frames: 0,
            ..LIMITS
        },
        Limits {
            frames: 8193,
            ..LIMITS
        },
        Limits {
            message_bytes: 0,
            ..LIMITS
        },
        Limits {
            message_bytes: 1_048_577,
            ..LIMITS
        },
        Limits {
            wire_bytes: 2047,
            ..LIMITS
        },
        Limits {
            wire_bytes: 8_388_609,
            ..LIMITS
        },
        Limits {
            lookback_seconds: 0,
            ..LIMITS
        },
        Limits {
            lookback_seconds: 2_595_601,
            ..LIMITS
        },
        Limits {
            entries: 5001,
            ..LIMITS
        },
    ] {
        assert_eq!(
            QUERY.prepare(logs(), limits, &mut buf).err(),
            Some(Error::Limit)
        );
    }
    let mut tiny = [9; 10];
    assert_eq!(
        QUERY.prepare(logs(), LIMITS, &mut tiny).err(),
        Some(Error::Limit)
    );
    cleared(&tiny);
}

#[test]
fn operation_cost_approval_tenant_and_terminal_nonce_are_required() {
    let mut host = [0; 253];
    let mut audience = [0; 256];
    let owner = owner(&mut host, &mut audience);
    let mut buf = [5; 512];
    let mut exhausted = resume(&owner, u64::MAX.saturating_sub(1));
    let terminal = next_submission(&exhausted);
    drop(ok(exhausted.authorize(
        prepare(&mut buf),
        terminal,
        budget(),
    )));
    assert_eq!(exhausted.high_water_mark(), u64::MAX);
    let last = report(&exhausted);
    assert_eq!(last.nonce, u64::MAX);
    // A caller that wraps its counter must not open either stream.
    let (wrapped, overflow) = last.nonce.overflowing_add(1);
    assert!(overflow);
    assert_eq!(wrapped, 0);
    for rejected in [terminal, wrapped] {
        assert_eq!(
            exhausted
                .authorize(prepare(&mut buf), rejected, budget())
                .err(),
            Some(Error::Intent)
        );
        assert_eq!(exhausted.high_water_mark(), u64::MAX);
        assert_eq!(report(&exhausted), last);
        cleared(&buf);
    }

    let mut session = resume(&owner, 0);
    let first = next_submission(&session);
    assert_eq!((session.high_water_mark(), first), (0, 1));
    let wrong = ok(QUERY.prepare(other_endpoint().source(), LIMITS, &mut buf));
    assert_eq!(
        session.authorize(wrong, first, budget()).err(),
        Some(Error::Scope)
    );
    for approval in [Approval::Destructive, Approval::Mutation] {
        assert_eq!(
            session
                .authorize(
                    prepare(&mut buf),
                    first,
                    Budget {
                        approval,
                        ..budget()
                    }
                )
                .err(),
            Some(Error::Intent)
        );
    }
    for (timeout_seconds, max_delay_seconds) in [(0, 1), (61, 1), (30, 301)] {
        assert_eq!(
            session
                .authorize(
                    prepare(&mut buf),
                    first,
                    Budget {
                        timeout_seconds,
                        max_delay_seconds,
                        ..budget()
                    }
                )
                .err(),
            Some(Error::Deadline)
        );
    }
    assert_eq!(session.high_water_mark(), 0);
    assert_eq!(
        session
            .authorize(prepare(&mut buf), wrapped, budget())
            .err(),
        Some(Error::Intent)
    );
    assert!(session.last_submission().is_none());
    // Strictly increasing, not necessarily consecutive.
    let skipped = ok(first.checked_add(1).ok_or(Error::Intent));
    drop(ok(session.authorize(prepare(&mut buf), skipped, budget())));
    assert_eq!(session.high_water_mark(), 2);
    cleared(&buf);
}

#[test]
fn no_open_for_stale_generation_short_scratch_wrong_peer_or_time() {
    let mut host = [0; 253];
    let mut audience = [0; 256];
    let owner = owner(&mut host, &mut audience);
    for (query, expected) in [
        (
            Query {
                start: 1_700_000_001_000_000_000,
                ..QUERY
            },
            Error::Input,
        ),
        (
            Query {
                start: 1_699_999_979_999_999_999,
                ..QUERY
            },
            Error::Limit,
        ),
    ] {
        let mock = Mock::new(&[]);
        let mut buf = [0; 512];
        let mut session = session(&owner);
        let prepared = ok(query.prepare(logs(), LIMITS, &mut buf));
        let auth = ok(session.authorize(prepared, next_submission(&session), budget()));
        assert_eq!(run(0, auth, &mock, visit), Err(expected));
        mock.counts(0, 0, 0, 0);
    }
    for origin in [None, Some(other_endpoint())] {
        let mock = Mock {
            origin,
            ..Mock::new(&[])
        };
        let mut session = session(&owner);
        let mut buf = [0; 512];
        assert_eq!(
            run(1, permit(&mut session, &mut buf), &mock, visit),
            Err(Error::Scope)
        );
        mock.counts(0, 0, 0, 0);
    }
    let mut target = [0; 512];
    let mock = Mock::new(&[]);
    let mut scratch = [77; 127];
    let mut first = session(&owner);
    let auth = permit(&mut first, &mut target);
    assert_eq!(
        auth.execute_blocking(&mock, now, &mut scratch, visit),
        Err(Error::Limit)
    );
    cleared(&scratch);
    let mut second = session(&owner);
    ok(owner.revoke());
    assert!(matches!(
        run(0, permit(&mut second, &mut target), &mock, visit),
        Err(Error::Credential(_))
    ));
    assert_eq!(report(&second).phase, DeliveryPhase::NotSent);
    mock.counts(0, 0, 0, 0);
}

#[test]
fn no_handoff_outside_permit_validity_or_expiring_lifetime() {
    let mut host = [0; 253];
    let mut audience = [0; 256];
    let mut owner = owner(&mut host, &mut audience);
    let mut buf = [5; 512];
    let mock = Mock::new(&[]);
    for (start, end) in [
        (1_700_000_001, 1_700_000_061),
        (1_699_999_994, 1_700_000_060),
        (1_700_000_000, 1_700_000_029),
    ] {
        let validity = ok(PermitValidity::new(
            PermitTimestamp::from_seconds(start),
            PermitTimestamp::from_seconds(end),
        ));
        let mut session = session(&owner);
        let auth = ok(session.authorize(
            prepare(&mut buf),
            next_submission(&session),
            Budget {
                validity,
                ..budget()
            },
        ));
        assert_eq!(run(1, auth, &mock, visit), Err(Error::Deadline));
    }
    let mut old = session(&owner);
    ok(owner.rotate(token(), lifetime(29), now().monotonic));
    assert!(matches!(
        run(0, permit(&mut old, &mut buf), &mock, visit),
        Err(Error::Credential(_))
    ));
    let mut fresh = session(&owner);
    assert_eq!(
        run(2, permit(&mut fresh, &mut buf), &mock, visit),
        Err(Error::Deadline)
    );
    mock.counts(0, 0, 0, 0);
}

#[test]
fn bearer_header_capacity_fails_before_connect_and_releases_the_generation() {
    let mut host = [0; 253];
    let mut audience = [0; 256];
    let mut owner = owner(&mut host, &mut audience);
    let mut synthetic = [b'x'; cloud_sdk::transport::MAX_HEADER_VALUE_BYTES];
    let token = ok(ProductToken::from_mut_bytes(&mut synthetic));
    cleared(&synthetic);
    ok(owner.rotate(token, lifetime(60), now().monotonic));
    let mut session = session(&owner);
    let mock = Mock::new(&[]);
    let mut target = [0; 512];
    assert_eq!(
        run(0, permit(&mut session, &mut target), &mock, visit),
        Err(Error::Limit)
    );
    mock.counts(0, 0, 0, 0);
    assert_eq!(report(&session).phase, DeliveryPhase::NotSent);
    assert!(owner.snapshot(owner.scope(), now().monotonic).is_ok());
    cleared(&target);
}
