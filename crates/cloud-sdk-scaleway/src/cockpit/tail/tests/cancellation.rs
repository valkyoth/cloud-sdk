use super::*;

#[test]
fn abandoning_an_unpolled_future_clears_scratch_and_spends_nonce() {
    let mut host = [0; 253];
    let mut audience = [0; 256];
    let owner = owner(&mut host, &mut audience);
    let mut session = session(&owner);
    let mock = Mock::new(&[]);
    let mut scratch = [6; 2048];
    let mut target = [7; 512];
    let future = permit(&mut session, &mut target).execute_async(&mock, now, &mut scratch, visit);
    drop(future);
    cleared(&scratch);
    cleared(&target);
    assert_eq!(report(&session).outcome, Err(Error::Cancelled));
    assert_eq!(report(&session).phase, DeliveryPhase::NotSent);
    assert_eq!(session.high_water_mark(), 17);
    mock.counts(0, 0, 0, 0);
    assert!(owner.snapshot(owner.scope(), now().monotonic).is_ok());
}

#[test]
fn abandoned_or_cooperatively_cancelled_handshake_and_read() {
    for mode in [Opening::PauseBefore, Opening::PauseAfter, Opening::Normal] {
        for cooperative in [false, true] {
            let mut host = [0; 253];
            let mut audience = [0; 256];
            let owner = owner(&mut host, &mut audience);
            let mut session = session(&owner);
            let mut scratch = [6; 2048];
            let mut storage = [7; 512];
            let mock = Mock {
                opening: mode,
                ..Mock::new(&[Step::Text(SIMPLE), Step::Pending])
            };
            let stop = Cell::new(false);
            {
                let approved = permit(&mut session, &mut storage);
                let mut cx = Context::from_waker(Waker::noop());
                if cooperative {
                    let clock = || Observation {
                        cancelled: stop.get(),
                        ..now()
                    };
                    let mut future =
                        pin!(approved.execute_local_async(&mock, clock, &mut scratch, visit));
                    assert_eq!(future.as_mut().poll(&mut cx), Poll::Pending);
                    stop.set(true);
                    assert_eq!(
                        future.as_mut().poll(&mut cx),
                        Poll::Ready(Err(Error::Cancelled))
                    );
                } else {
                    let mut future = pin!(approved.execute_async(&mock, now, &mut scratch, visit));
                    assert_eq!(future.as_mut().poll(&mut cx), Poll::Pending);
                }
            }
            cleared(&scratch);
            cleared(&storage);
            let result = report(&session);
            assert_eq!(result.outcome, Err(Error::Cancelled));
            assert_eq!(result.needs_reconciliation(), mode != Opening::PauseBefore);
            assert_eq!(
                owner.snapshot(owner.scope(), now().monotonic).is_err(),
                mode == Opening::PauseAfter
            );
            match mode {
                Opening::PauseBefore => {
                    mock.counts(0, 0, 0, 0);
                    assert_eq!(result.phase, DeliveryPhase::NotSent);
                }
                Opening::PauseAfter => {
                    mock.counts(1, 1, 0, 1);
                    assert_eq!(result.phase, DeliveryPhase::PossiblySent);
                }
                _ => {
                    mock.counts(1, 1, 2, 1);
                    assert_eq!(result.phase, DeliveryPhase::ResponseStarted);
                    assert_eq!(result.progress.lines, 1);
                    assert_eq!(result.status, Some(101));
                }
            }
        }
    }
}

#[test]
fn pending_stream_survives_another_dispatch_until_rejection() {
    let mut host = [0; 253];
    let mut audience = [0; 256];
    let owner = owner(&mut host, &mut audience);
    let mut session = session(&owner);
    let mut scratch = [6; 2048];
    let mut storage = [7; 512];
    let mock = Mock::new(&[Step::Pending]);
    let mut cx = Context::from_waker(Waker::noop());
    let approved = permit(&mut session, &mut storage);
    let mut future = pin!(approved.execute_async(&mock, now, &mut scratch, visit));
    assert_eq!(future.as_mut().poll(&mut cx), Poll::Pending);

    let other = ok(owner.snapshot(owner.scope(), now().monotonic));
    let dispatch = ok(other.reserve_dispatch(owner.scope(), now().monotonic));
    assert_eq!(future.as_mut().poll(&mut cx), Poll::Pending);
    ok(dispatch.reject());
    assert!(matches!(
        future.as_mut().poll(&mut cx),
        Poll::Ready(Err(Error::Credential(_)))
    ));
    mock.counts(1, 1, 1, 1);
}

#[test]
fn pending_stream_stops_on_either_deadline_rollback_or_revocation() {
    for case in 0..6 {
        let mut host = [0; 253];
        let mut audience = [0; 256];
        let owner = owner(&mut host, &mut audience);
        let mut session = session(&owner);
        let mut scratch = [6; 2048];
        let mut storage = [7; 512];
        let mock = Mock::new(&[Step::Pending]);
        let observed = Cell::new(now());
        let next = match case {
            0 => Observation {
                monotonic: CredentialTimestamp::from_seconds(40),
                ..now()
            },
            1 => Observation {
                utc: PermitTimestamp::from_seconds(1_700_000_030),
                ..now()
            },
            2 => Observation {
                monotonic: CredentialTimestamp::from_seconds(9),
                ..now()
            },
            3 => Observation {
                utc: PermitTimestamp::from_seconds(1_699_999_999),
                ..now()
            },
            4 => Observation {
                monotonic: CredentialTimestamp::from_seconds(70),
                ..now()
            },
            _ => now(),
        };
        {
            let approved = permit(&mut session, &mut storage);
            let mut cx = Context::from_waker(Waker::noop());
            let mut future =
                pin!(approved.execute_local_async(&mock, || observed.get(), &mut scratch, visit));
            assert_eq!(future.as_mut().poll(&mut cx), Poll::Pending);
            observed.set(next);
            if case == 5 {
                ok(owner.revoke());
            }
            let second = future.as_mut().poll(&mut cx);
            match case {
                4 => assert_eq!(
                    second,
                    Poll::Ready(Err(Error::Credential(CredentialError::Expired)))
                ),
                5 => assert!(matches!(second, Poll::Ready(Err(Error::Credential(_))))),
                _ => assert_eq!(second, Poll::Ready(Err(Error::Deadline))),
            }
        }
        mock.counts(1, 1, 1, 1);
        assert!(report(&session).needs_reconciliation());
        cleared(&scratch);
        cleared(&storage);
    }
}

#[test]
fn rotation_in_visitor_counts_accepted_event_and_never_switches_generations() {
    let mut host = [0; 253];
    let mut audience = [0; 256];
    let mut owner = owner(&mut host, &mut audience);
    let mut session = session(&owner);
    let mut target = [0; 512];
    let mock = Mock::new(&[Step::Text(MESSAGE), Step::Text(SIMPLE)]);
    let result = run(0, permit(&mut session, &mut target), &mock, |_| {
        ok(owner.rotate(token(), lifetime(60), now().monotonic));
        Flow::Continue
    });
    assert!(matches!(result, Err(Error::Credential(_))));
    assert_eq!(report(&session).generation, 1);
    assert_eq!(report(&session).progress.lines, 3);
    assert_eq!(report(&session).progress.reported_drops, 1);
    mock.counts(1, 1, 1, 1);
    assert_eq!(
        ok(owner.snapshot(owner.scope(), now().monotonic))
            .generation()
            .get(),
        2
    );
}

#[test]
fn the_clock_at_header_handoff_is_part_of_the_checked_window() {
    for mode in 0..3 {
        for late in [false, true] {
            let mut host = [0; 253];
            let mut audience = [0; 256];
            let owner = owner(&mut host, &mut audience);
            let mut session = session(&owner);
            let mock = Mock::new(&[]);
            let clock = || {
                if mock.counts.connects.load(SeqCst) == 1 && mock.counts.headers.load(SeqCst) == 0 {
                    Observation {
                        utc: PermitTimestamp::from_seconds(if late {
                            1_700_000_006
                        } else {
                            1_700_000_001
                        }),
                        ..now()
                    }
                } else {
                    now()
                }
            };
            let mut buf = [5; 512];
            let mut scratch = [6; 2048];
            let auth = permit(&mut session, &mut buf);
            let result = match mode {
                0 => auth.execute_blocking(&mock, clock, &mut scratch, visit),
                1 => send(auth.execute_async(&mock, clock, &mut scratch, visit)),
                _ => ready(auth.execute_local_async(&mock, clock, &mut scratch, visit)),
            };
            assert_eq!(result, Err(Error::Deadline));
            let count = usize::from(!late);
            mock.counts(1, count, 0, count);
            assert_eq!(report(&session).needs_reconciliation(), !late);
            cleared(&scratch);
        }
    }
}
