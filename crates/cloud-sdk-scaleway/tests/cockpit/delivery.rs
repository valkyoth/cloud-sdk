use super::*;
use cloud_sdk::{
    authentication::CredentialAttemptStatus,
    transport::{StatusCode, TransportFailure},
};
use core::cell::Cell;

fn deletion() -> Request<'static> {
    Request::Rules(Ruler::Metrics, Rules::DeleteNamespace("ops"))
}

const DELETE: Action = Action::MetricDeleteNamespace;

#[test]
fn separate_scopes_origins_and_token_grants() -> Result<(), Error> {
    let dest = source(CockpitKind::Metrics);
    let mut issuer_host = [0; 253];
    let mut audience = [0; 512];
    let owner = owner(dest, &mut issuer_host, &mut audience);
    for other in [
        source(CockpitKind::Logs),
        ok(Source::new(
            ok(ProjectId::new(SILENCE)),
            Region::FrPar,
            CockpitKind::Metrics,
            ok(ResourceId::new(SOURCE)),
        )),
        ok(Source::new(
            ok(ProjectId::new(PROJECT)),
            Region::NlAms,
            CockpitKind::Metrics,
            ok(ResourceId::new(SOURCE)),
        )),
        ok(Source::new(
            ok(ProjectId::new(PROJECT)),
            Region::FrPar,
            CockpitKind::Metrics,
            ok(ResourceId::new(SILENCE)),
        )),
    ] {
        assert!(Session::new(other, GRANTS, &owner, now().monotonic, 0).is_err());
    }
    assert!(matches!(
        Session::new(dest, &[], &owner, now().monotonic, 0),
        Err(Error::Permission)
    ));
    let mut read = Session::new(dest, &[Grant::ReadMetrics], &owner, now().monotonic, 0)?;
    let mut client = Session::new(dest, GRANTS, &owner, now().monotonic, 0)?;
    let mut storage = [0; 512];
    let mut host = [0; 253];
    let mut buffers = Buffers::new();
    let initial = prepared(deletion(), &mut storage);
    let mut mock = Mock::new(&mut host, &initial, "", "");
    let result = read.submit_blocking(
        &mock,
        initial,
        next_nonce(&read),
        budget(DELETE),
        now,
        buffers.scratch(),
    );
    assert_eq!(result.err(), Some(Error::Permission));
    assert_eq!(read.high_water_mark(), 1);
    let other = prepared(Request::Traces(Traces::Echo), &mut storage);
    let result = client.submit_blocking(
        &mock,
        other,
        next_nonce(&client),
        budget(Action::TraceEcho),
        now,
        buffers.scratch(),
    );
    assert_eq!(result.err(), Some(Error::Scope));
    assert_eq!(client.high_water_mark(), 1);
    mock.switched = true;
    let result = send(client.submit_async(
        &mock,
        prepared(deletion(), &mut storage),
        next_nonce(&client),
        budget(DELETE),
        now,
        buffers.scratch(),
    ));
    assert_eq!(result.err(), Some(Error::Scope));
    assert_eq!(client.high_water_mark(), 2);
    assert_eq!(mock.calls(), 0);
    assert_eq!(owner.status().1, CredentialAttemptStatus::Open);
    buffers.cleared();
    Ok(())
}

#[test]
fn c13_review_delay_nonce_and_caps() -> Result<(), Error> {
    let dest = source(CockpitKind::Metrics);
    let mut issuer_host = [0; 253];
    let mut audience = [0; 512];
    let owner = owner(dest, &mut issuer_host, &mut audience);
    let mut client = Session::new(dest, GRANTS, &owner, now().monotonic, 1)?;
    let mut storage = [0; 512];
    let mut host = [0; 253];
    let mut buffers = Buffers::new();
    let mock = Mock::new(&mut host, &prepared(deletion(), &mut storage), "", "");
    for (approval, expected) in [
        (budget(Action::MetricBuild), Error::Intent),
        (
            Budget {
                approval: budget(Action::MetricBuild).approval,
                ..budget(DELETE)
            },
            Error::Workflow(WorkflowError::WrongApproval),
        ),
        (
            Budget {
                remote: RemoteState::Unchecked,
                ..budget(DELETE)
            },
            Error::Workflow(WorkflowError::Precondition),
        ),
        (
            Budget {
                remote: RemoteState::NoChange,
                ..budget(DELETE)
            },
            Error::Workflow(WorkflowError::NoChange),
        ),
        (
            Budget {
                timeout_seconds: 91,
                ..budget(DELETE)
            },
            Error::Deadline,
        ),
        (
            Budget {
                max_delay_seconds: 301,
                ..budget(DELETE)
            },
            Error::Deadline,
        ),
    ] {
        let nonce = next_nonce(&client);
        let result = ready(client.submit_local_async(
            &mock,
            prepared(deletion(), &mut storage),
            nonce,
            approval,
            now,
            buffers.scratch(),
        ));
        assert_eq!(result.err(), Some(expected));
        let replay = client.submit_blocking(
            &mock,
            prepared(deletion(), &mut storage),
            nonce,
            budget(DELETE),
            now,
            buffers.scratch(),
        );
        assert_eq!(replay.err(), Some(Error::Intent));
        assert_eq!(
            client.last_submission().ok_or(Error::Response)?.delivery,
            Delivery::Unattempted
        );
        buffers.cleared();
    }
    assert_eq!(client.high_water_mark(), 7);
    let delayed = || Observation {
        utc: PermitTimestamp::from_seconds(1_700_000_006),
        ..now()
    };
    let result = client.submit_blocking(
        &mock,
        prepared(deletion(), &mut storage),
        next_nonce(&client),
        budget(DELETE),
        delayed,
        buffers.scratch(),
    );
    assert_eq!(result.err(), Some(Error::Deadline));
    assert_eq!(client.high_water_mark(), 8);
    let result = client.submit_blocking(
        &mock,
        prepared(deletion(), &mut storage),
        next_nonce(&client),
        budget(DELETE),
        now,
        Scratch {
            body: &mut buffers.body,
            headers: &mut [7; 139],
        },
    );
    assert_eq!(result.err(), Some(Error::Limit));
    assert_eq!(client.high_water_mark(), 9);
    assert_eq!(mock.calls(), 0);
    assert_eq!(owner.status().1, CredentialAttemptStatus::Open);
    Ok(())
}

#[test]
fn cancellation_on_both_sides_of_handoff() -> Result<(), Error> {
    for mode in [0, 1, 2] {
        let dest = source(CockpitKind::Metrics);
        let mut issuer_host = [0; 253];
        let mut audience = [0; 512];
        let owner = owner(dest, &mut issuer_host, &mut audience);
        let mut client = Session::new(dest, GRANTS, &owner, now().monotonic, 0)?;
        let mut storage = [0; 512];
        let mut host = [0; 253];
        let mut buffers = Buffers::new();
        let initial = prepared(deletion(), &mut storage);
        let mut mock = Mock::new(&mut host, &initial, "text/plain", "partial");
        mock.pending = true;
        drop(client.submit_async(
            &mock,
            initial,
            next_nonce(&client),
            budget(DELETE),
            now,
            buffers.scratch(),
        ));
        assert_eq!(client.high_water_mark(), 1);
        assert_eq!(
            client.last_submission().ok_or(Error::Response)?.phase,
            DeliveryPhase::NotSent
        );
        assert_eq!(owner.status().1, CredentialAttemptStatus::Open);
        buffers.cleared();
        let cancelled = || Observation {
            cancelled: true,
            ..now()
        };
        let cancelled_nonce = next_nonce(&client);
        let result = client.submit_blocking(
            &mock,
            prepared(deletion(), &mut storage),
            cancelled_nonce,
            budget(DELETE),
            cancelled,
            buffers.scratch(),
        );
        assert_eq!(result.err(), Some(Error::Cancelled));
        assert_eq!(client.high_water_mark(), 2);
        assert_eq!(mock.calls(), 0);
        let pending_nonce = next_nonce(&client);
        {
            let stop = Cell::new(false);
            let clock = || match (mode, stop.get()) {
                (1, true) => cancelled(),
                (2, true) => Observation {
                    monotonic: CredentialTimestamp::from_seconds(41),
                    ..now()
                },
                _ => now(),
            };
            let mut future = pin!(client.submit_local_async(
                &mock,
                prepared(deletion(), &mut storage),
                pending_nonce,
                budget(DELETE),
                clock,
                buffers.scratch()
            ));
            let mut cx = Context::from_waker(Waker::noop());
            assert!(future.as_mut().poll(&mut cx).is_pending());
            stop.set(true);
            if mode != 0 {
                let Poll::Ready(value) = future.as_mut().poll(&mut cx) else {
                    unreachable!()
                };
                assert_eq!(
                    value.err(),
                    Some(if mode == 1 {
                        Error::Cancelled
                    } else {
                        Error::Deadline
                    })
                );
            }
        }
        buffers.cleared();
        assert_eq!(storage, [0; 512]);
        assert_eq!(owner.status().1, CredentialAttemptStatus::Rejected);
        assert_eq!(mock.calls(), 1);
        let record = client.last_submission().ok_or(Error::Response)?;
        assert_eq!(record.nonce, 3);
        assert_eq!(client.high_water_mark(), 3);
        assert_eq!(
            record.delivery,
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        assert!(record.needs_reconciliation());
        let next = client.submit_blocking(
            &mock,
            prepared(deletion(), &mut storage),
            next_nonce(&client),
            budget(DELETE),
            now,
            buffers.scratch(),
        );
        assert_eq!(next.err(), Some(Error::Pending));
        assert_eq!(client.high_water_mark(), 3);
        assert_eq!(
            client.reconcile(DELETE, cancelled_nonce, Resolution::NotApplied),
            Err(Error::Intent)
        );
        client.reconcile(DELETE, pending_nonce, Resolution::Partial)?;
        assert_eq!(client.high_water_mark(), 3);
        assert_eq!(
            client.last_submission().ok_or(Error::Response)?.delivery,
            Delivery::Reconciled(Resolution::Partial)
        );
    }
    Ok(())
}

#[test]
fn transport_classification_and_late_errors() -> Result<(), Error> {
    for mode in 0..=7 {
        let dest = source(CockpitKind::Metrics);
        let mut issuer_host = [0; 253];
        let mut audience = [0; 512];
        let owner = owner(dest, &mut issuer_host, &mut audience);
        let mut client = Session::new(dest, GRANTS, &owner, now().monotonic, 0)?;
        let mut storage = [0; 512];
        let mut host = [0; 253];
        let mut buffers = Buffers::new();
        let initial = prepared(deletion(), &mut storage);
        let mut mock = Mock::new(&mut host, &initial, "", "");
        let expected = match mode {
            0 => {
                mock.status = StatusCode::new(401).ok_or(Error::Invalid)?;
                Error::Status(401)
            }
            1 => {
                mock.status = StatusCode::new(429).ok_or(Error::Invalid)?;
                Error::Throttled
            }
            2 => {
                mock.failure = Some(TransportFailure::not_sent(()));
                Error::Transport
            }
            3 => {
                mock.failure = Some(TransportFailure::response_started_with_status(
                    StatusCode::new(403).ok_or(Error::Invalid)?,
                    (),
                ));
                Error::Transport
            }
            4 => {
                mock.media = "application/json";
                mock.body = r#"{"status":"success"}"#.into();
                mock.header = Some("location");
                Error::Media
            }
            5 => {
                mock.status = StatusCode::new(302).ok_or(Error::Invalid)?;
                Error::Status(302)
            }
            6 => {
                mock.body = r#"{"status":"error","error":"private text"}"#.into();
                mock.media = "application/json";
                Error::Query
            }
            _ => {
                mock.body = "{}".into();
                mock.media = "application/octet-stream";
                Error::Media
            }
        };
        let result = send(client.submit_async(
            &mock,
            initial,
            next_nonce(&client),
            budget(DELETE),
            now,
            buffers.scratch(),
        ));
        assert_eq!(result.err(), Some(expected), "{mode}");
        assert_eq!(client.high_water_mark(), 1);
        let record = client.last_submission().ok_or(Error::Response)?;
        assert_eq!(record.needs_reconciliation(), mode != 2);
        assert_eq!(
            record.phase,
            if mode == 2 {
                DeliveryPhase::NotSent
            } else {
                DeliveryPhase::ResponseStarted
            }
        );
        assert_eq!(
            owner.status().1 == CredentialAttemptStatus::Rejected,
            matches!(mode, 0 | 3)
        );
        if mode == 3 {
            assert_eq!(record.status, Some(403));
        }
        buffers.cleared();
        assert_eq!(mock.calls(), 1);
    }
    Ok(())
}

#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
#[test]
fn native_clients_use_scoped_host_and_timeout_without_io() {
    let source = source(CockpitKind::Logs);
    let mut host = [0; 253];
    let mut audience = [0; 512];
    let owner = owner(source, &mut host, &mut audience);
    let build = || ok(Session::new(source, GRANTS, &owner, now().monotonic, 57));
    #[cfg(feature = "blocking-rustls")]
    {
        assert!(matches!(
            build().blocking_rustls(61, 1),
            Err(Error::Deadline)
        ));
        let client = ok(build().blocking_rustls(30, 5));
        assert_eq!(client.session().high_water_mark(), 57);
        assert_eq!(client.into_session().high_water_mark(), 57);
    }
    #[cfg(feature = "async-rustls")]
    {
        assert!(matches!(build().async_rustls(30, 31), Err(Error::Deadline)));
        let client = ok(build().async_rustls(30, 5));
        assert_eq!(client.session().high_water_mark(), 57);
        assert_eq!(client.into_session().high_water_mark(), 57);
    }
}
