use super::*;

#[test]
fn no_redirects_or_retry_and_precise_generation_lockout() {
    use ConnectError as C;
    use DeliveryPhase::{NotSent, PossiblySent, ResponseStarted};
    use Opening as O;
    for (mode, failure, phase, status, locked) in [
        (O::WrongPeer, Error::Scope, NotSent, None, false),
        (O::Early(C::NotSent), Error::Transport, NotSent, None, false),
        (O::WithoutAuth, Error::Upgrade, NotSent, None, false),
        (O::WrongSocket, Error::Scope, PossiblySent, None, true),
        (O::Head(0), Error::Upgrade, PossiblySent, None, true),
        (O::Head(16_385), Error::Limit, PossiblySent, None, true),
        (
            O::Failure(C::NotSent),
            Error::Transport,
            NotSent,
            None,
            false,
        ),
        (
            O::Failure(C::Uncertain),
            Error::Transport,
            PossiblySent,
            None,
            true,
        ),
        (
            O::Failure(C::Invalid),
            Error::Upgrade,
            PossiblySent,
            None,
            true,
        ),
        (
            O::Failure(C::Status(101)),
            Error::Upgrade,
            PossiblySent,
            None,
            true,
        ),
        (
            O::Failure(C::Status(401)),
            Error::Status(401),
            ResponseStarted,
            Some(401),
            true,
        ),
        (
            O::Status(403),
            Error::Status(403),
            ResponseStarted,
            Some(403),
            true,
        ),
        (
            O::Status(200),
            Error::Status(200),
            ResponseStarted,
            Some(200),
            false,
        ),
        (
            O::Status(307),
            Error::Status(307),
            ResponseStarted,
            Some(307),
            false,
        ),
        (
            O::Failure(C::Status(429)),
            Error::Throttled,
            ResponseStarted,
            Some(429),
            false,
        ),
        (
            O::ChangedPeer,
            Error::Scope,
            ResponseStarted,
            Some(101),
            false,
        ),
    ] {
        for executor in 0..3 {
            let mut host = [0; 253];
            let mut audience = [0; 256];
            let owner = owner(&mut host, &mut audience);
            let mut session = session(&owner);
            let mock = Mock::opening(mode);
            let mut storage = [5; 512];
            assert_eq!(
                run(executor, permit(&mut session, &mut storage), &mock, visit),
                Err(failure)
            );
            let record = report(&session);
            assert_eq!(record.nonce, 17);
            assert_eq!(record.phase, phase);
            assert_eq!(record.status, status);
            assert_eq!(record.outcome, Err(failure));
            assert_eq!(
                owner.snapshot(owner.scope(), now().monotonic).is_err(),
                locked
            );
            assert_eq!(mock.counts.connects.load(SeqCst), 1);
            cleared(&storage);
            if phase != NotSent {
                assert!(record.needs_reconciliation());
                let next = next_submission(&session);
                assert_eq!(next, 18);
                assert_eq!(
                    session
                        .authorize(prepare(&mut storage), next, budget())
                        .err(),
                    Some(Error::Pending)
                );
                assert_eq!(
                    session.reconcile(next, Resolution::Partial),
                    Err(Error::Intent)
                );
                ok(session.reconcile(record.nonce, Resolution::Partial));
                assert!(!report(&session).needs_reconciliation());
            }
            assert_eq!(
                session
                    .authorize(prepare(&mut storage), record.nonce, budget())
                    .err(),
                Some(Error::Intent)
            );
            assert_eq!(session.high_water_mark(), 17);
        }
    }
}

#[test]
fn no_hidden_frame_loss_or_capacity_overrun() {
    use Incoming::{Binary, Control, Text};
    let packet = |incoming, frames, wire_bytes| {
        Step::Packet(Packet {
            incoming,
            wire_bytes,
            frames,
        })
    };
    for (step, expected) in [
        (packet(Binary, 1, 100), Error::Binary),
        (packet(Control, 0, 50), Error::Protocol),
        (packet(Text(11), 2, 12), Error::Protocol),
        (packet(Text(2049), 1, 2051), Error::Limit),
        (packet(Control, 10, 20), Error::Limit),
        (packet(Control, 1, 8193), Error::Limit),
        (Step::Error(ReadError::Loss), Error::Loss),
        (Step::Error(ReadError::Protocol), Error::Protocol),
        (Step::Error(ReadError::Transport), Error::Transport),
        (Step::Error(ReadError::Cancelled), Error::Cancelled),
        (Step::Error(ReadError::Deadline), Error::Deadline),
        (Step::Error(ReadError::Limit), Error::Limit),
    ] {
        let mut host = [0; 253];
        let mut audience = [0; 256];
        let owner = owner(&mut host, &mut audience);
        let steps = [step];
        for mode in 0..3 {
            let mock = Mock::new(&steps);
            let mut session = session(&owner);
            let mut buf = [5; 512];
            let auth = permit(&mut session, &mut buf);
            assert_eq!(run(mode, auth, &mock, visit), Err(expected));
            assert_eq!(report(&session).progress.accepted, 0);
            assert!(report(&session).needs_reconciliation());
            assert!(owner.snapshot(owner.scope(), now().monotonic).is_ok());
            mock.counts(1, 1, 1, 1);
        }
    }
}

#[test]
fn finite_stop_and_whole_event_consumer_accounting() {
    for mode in 0..3 {
        for decision in [Flow::Continue, Flow::Stop, Flow::Reject] {
            let mut host = [0; 253];
            let mut audience = [0; 256];
            let owner = owner(&mut host, &mut audience);
            let mut session = session(&owner);
            let mut storage = [5; 512];
            let req = ok(QUERY.prepare(
                logs(),
                Limits {
                    frames: 2,
                    ..LIMITS
                },
                &mut storage,
            ));
            let auth = ok(session.authorize(req, next_submission(&session), budget()));
            let mock = Mock::new(&[Step::Text(MESSAGE)]);
            let outcome = run(mode, auth, &mock, |_| decision).map(|r| r.outcome);
            let p = report(&session).progress;
            assert_eq!(p.checked, 1);
            assert_eq!(p.reported_drops, 1);
            match decision {
                Flow::Continue => assert_eq!(outcome, Ok(Ok(Stop::Limit))),
                Flow::Stop => assert_eq!(outcome, Ok(Ok(Stop::Consumer))),
                Flow::Reject => assert_eq!(outcome, Err(Error::Consumer)),
            }
            assert_eq!(p.lines, if decision == Flow::Reject { 0 } else { 3 });
            mock.counts(1, 1, 1, 1);
        }
    }
}
