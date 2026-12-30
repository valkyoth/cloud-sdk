use super::*;
use cloud_sdk::{
    authentication::CredentialAttemptStatus,
    transport::{StatusCode, TransportFailure},
};
use cloud_sdk_scaleway::workflow::{Delivery, Resolution};
use core::cell::Cell;

fn cancelled() -> Observation {
    Observation {
        cancelled: true,
        ..now()
    }
}

fn deadline() -> Observation {
    Observation {
        monotonic: CredentialTimestamp::from_seconds(40),
        ..now()
    }
}

#[test]
fn dropped_or_interrupted_future_closes_only_after_handoff() -> Test {
    for mode in 0..=2 {
        let (mut host, mut audience, mut target) = ([0; 253], [0; 1024], [0; 253]);
        let owner = owner(source()?, &mut host, &mut audience)?;
        let mut client = session(&owner)?;
        let mut mock = Mock::new(&mut target)?;
        mock.pending = true;
        let mut buffers = Buffers::new();
        let mut storage = [3; 100];
        drop(client.submit_async(
            &mock,
            prepare(&mut storage)?,
            next_nonce(&client)?,
            budget()?,
            now,
            buffers.scratch(),
        ));
        assert_eq!(storage, [0; 100]);
        buffers.cleared();
        assert_eq!(client.high_water_mark(), 1);
        assert_eq!(
            client.last_submission().ok_or("missing")?.completion,
            Completion::Cancelled
        );
        let cancelled_nonce = next_nonce(&client)?;
        let before = client.submit_blocking(
            &mock,
            prepare(&mut storage)?,
            cancelled_nonce,
            budget()?,
            cancelled,
            buffers.scratch(),
        );
        assert_eq!(before.err(), Some(Error::Cancelled));
        assert_eq!(client.high_water_mark(), 2);
        assert_eq!(owner.status().1, CredentialAttemptStatus::Open);
        assert_eq!(mock.calls(), 0);
        let pending_nonce = next_nonce(&client)?;
        {
            let observation = Cell::new(now());
            let mut pending = pin!(client.submit_local_async(
                &mock,
                prepare(&mut storage)?,
                pending_nonce,
                budget()?,
                || observation.get(),
                buffers.scratch()
            ));
            let mut cx = Context::from_waker(Waker::noop());
            assert!(pending.as_mut().poll(&mut cx).is_pending());
            if mode != 0 {
                observation.set(if mode == 1 { cancelled() } else { deadline() });
                let Poll::Ready(r) = pending.as_mut().poll(&mut cx) else {
                    return Err("interrupted dispatch still pending".into());
                };
                assert_eq!(
                    r.err(),
                    Some(if mode == 1 {
                        Error::Cancelled
                    } else {
                        Error::Deadline
                    })
                );
            }
        }
        buffers.cleared();
        assert_eq!(storage, [0; 100]);
        assert_eq!(owner.status().1, CredentialAttemptStatus::Rejected);
        assert_eq!(mock.calls(), 1);
        let record = client.last_submission().ok_or("missing")?;
        assert_eq!(record.nonce, 3);
        assert_eq!(client.high_water_mark(), 3);
        assert_eq!(
            record.delivery,
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        assert!(record.needs_reconciliation());
        let next = client.submit_blocking(
            &mock,
            prepare(&mut storage)?,
            next_nonce(&client)?,
            budget()?,
            now,
            buffers.scratch(),
        );
        assert_eq!(next.err(), Some(Error::Pending));
        assert_eq!(client.high_water_mark(), 3);
        assert_eq!(
            client.reconcile(cancelled_nonce, Resolution::NotApplied),
            Err(Error::Intent)
        );
        client.reconcile(pending_nonce, Resolution::Partial)?;
        assert_eq!(client.high_water_mark(), 3);
        assert_eq!(
            client.last_submission().ok_or("missing")?.delivery,
            Delivery::Reconciled(Resolution::Partial)
        );
        assert_eq!(
            client.reconcile(pending_nonce, Resolution::Partial),
            Err(Error::Intent)
        );
        assert_eq!(mock.calls(), 1);
    }
    Ok(())
}

#[test]
fn observation_regression_equality_deadline_and_late_cancellation() -> Test {
    let regressed = Observation {
        monotonic: CredentialTimestamp::from_seconds(9),
        ..now()
    };
    let wall = Observation {
        utc: PermitTimestamp::from_seconds(1_699_999_999),
        ..now()
    };
    let delayed = Observation {
        utc: PermitTimestamp::from_seconds(1_700_000_006),
        ..now()
    };
    for (at, bad, expected, dispatched) in [
        (2, regressed, Error::Deadline, false),
        (2, wall, Error::Deadline, false),
        (3, delayed, Error::Deadline, false),
        (3, cancelled(), Error::Cancelled, false),
        (4, deadline(), Error::Deadline, true),
        (5, cancelled(), Error::Cancelled, true),
        (5, deadline(), Error::Deadline, true),
    ] {
        let (mut host, mut audience, mut target) = ([0; 253], [0; 1024], [0; 253]);
        let owner = owner(source()?, &mut host, &mut audience)?;
        let mut client = session(&owner)?;
        let mock = Mock::new(&mut target)?;
        let mut buffers = Buffers::new();
        let calls = Cell::new(0u8);
        let clock = || {
            calls.set(calls.get().saturating_add(1));
            if calls.get() >= at { bad } else { now() }
        };
        let r = client.submit_blocking(
            &mock,
            prepare(&mut [3; 100])?,
            next_nonce(&client)?,
            budget()?,
            clock,
            buffers.scratch(),
        );
        assert_eq!(r.err(), Some(expected));
        assert_eq!(client.high_water_mark(), 1);
        assert_eq!(mock.calls(), usize::from(dispatched));
        assert_eq!(owner.status().1, CredentialAttemptStatus::Open);
        let record = client.last_submission().ok_or("missing")?;
        assert_eq!(record.needs_reconciliation(), dispatched);
        assert_eq!(record.status, dispatched.then_some(200));
        buffers.cleared();
    }
    Ok(())
}

#[test]
fn no_redirects_retries_streams_or_unverified_data() -> Test {
    for case in 0..=18 {
        let (mut host, mut audience, mut target) = ([0; 253], [0; 1024], [0; 253]);
        let owner = owner(source()?, &mut host, &mut audience)?;
        let mut client = session(&owner)?;
        let mut mock = Mock::new(&mut target)?;
        let mut buffers = Buffers::new();
        let expected = match case {
            0..=4 => {
                let code = match case {
                    0 => 302,
                    1 => 401,
                    2 => 403,
                    3 => 429,
                    _ => 206,
                };
                mock.status = StatusCode::new(code).ok_or("status")?;
                if code == 302 {
                    mock.header = Some("location");
                }
                if code == 429 {
                    Error::Throttled
                } else {
                    Error::Status(code)
                }
            }
            5 => {
                mock.media =
                    "application/x-streamed-protobuf; proto=prometheus.ChunkedReadResponse";
                Error::Media
            }
            6 => {
                mock.media = "";
                Error::Media
            }
            7 => {
                mock.media = "application/x-protobuf;proto=prometheus.ChunkedReadResponse";
                Error::Media
            }
            8 => {
                mock.coding = "";
                Error::Encoding
            }
            9 => {
                mock.coding = "snappy, gzip";
                Error::Encoding
            }
            10 => {
                mock.header = Some("location");
                Error::Response
            }
            11 => {
                mock.body = b"\x00";
                Error::BlockLength
            }
            12 => {
                mock.body = b"\x02\x04\x0a\x01";
                Error::Protobuf
            }
            13 => {
                mock.failure = Some(TransportFailure::not_sent(()));
                Error::Transport
            }
            14 => {
                mock.failure = Some(TransportFailure::possibly_sent(()));
                Error::Transport
            }
            15 | 18 => {
                mock.failure = Some(TransportFailure::response_started_with_status(
                    StatusCode::new(if case == 15 { 403 } else { 103 }).ok_or("status")?,
                    (),
                ));
                Error::Transport
            }
            16 => {
                mock.body = b"";
                Error::Response
            }
            _ => {
                mock.coding = "identity";
                Error::Encoding
            }
        };
        let r = send(client.submit_async(
            &mock,
            prepare(&mut [3; 100])?,
            next_nonce(&client)?,
            budget()?,
            now,
            buffers.scratch(),
        ))?;
        assert_eq!(r.err(), Some(expected), "{case}");
        assert_eq!(client.high_water_mark(), 1);
        let record = client.last_submission().ok_or("missing")?;
        assert_eq!(record.completion, Completion::Failed);
        assert_eq!(record.needs_reconciliation(), case != 13);
        assert_eq!(
            record.phase,
            match case {
                13 => DeliveryPhase::NotSent,
                14 => DeliveryPhase::PossiblySent,
                _ => DeliveryPhase::ResponseStarted,
            }
        );
        assert_eq!(
            owner.status().1 == CredentialAttemptStatus::Rejected,
            matches!(case, 1 | 2 | 14 | 15 | 18)
        );
        assert_eq!(mock.calls(), 1);
        buffers.cleared();
    }
    Ok(())
}

#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
#[test]
fn native_clients_bind_total_timeout_before_any_io() -> Test {
    let (mut host, mut audience) = ([0; 253], [0; 1024]);
    let owner = owner(source()?, &mut host, &mut audience)?;
    let mut buffers = Buffers::new();
    #[cfg(feature = "blocking-rustls")]
    {
        assert!(matches!(
            session(&owner)?.blocking_rustls(301, 1),
            Err(Error::Deadline)
        ));
        let mut client = session(&owner)?.blocking_rustls(29, 1)?;
        let r = client.submit_blocking(
            prepare(&mut [0; 64])?,
            next_nonce(client.session())?,
            budget()?,
            cancelled,
            buffers.scratch(),
        );
        assert_eq!(r.err(), Some(Error::Deadline));
        assert_eq!(client.into_session().high_water_mark(), 1);
        buffers.cleared();
    }
    #[cfg(feature = "async-rustls")]
    {
        assert!(matches!(
            session(&owner)?.async_rustls(30, 31),
            Err(Error::Deadline)
        ));
        let mut client = session(&owner)?.async_rustls(29, 1)?;
        let r = send(client.submit_async(
            prepare(&mut [0; 64])?,
            next_nonce(client.session())?,
            budget()?,
            cancelled,
            buffers.scratch(),
        ))?;
        assert_eq!(r.err(), Some(Error::Deadline));
        assert_eq!(client.session().high_water_mark(), 1);
        let r = ready(client.submit_local_async(
            prepare(&mut [0; 64])?,
            next_nonce(client.session())?,
            budget()?,
            cancelled,
            buffers.scratch(),
        ))?;
        assert_eq!(r.err(), Some(Error::Deadline));
        assert_eq!(client.into_session().high_water_mark(), 2);
        buffers.cleared();
    }
    Ok(())
}
