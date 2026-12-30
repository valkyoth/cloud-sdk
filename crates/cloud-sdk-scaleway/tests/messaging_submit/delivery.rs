use super::*;
use cloud_sdk::authentication::{CredentialTimestamp, UnixTime};
use cloud_sdk_scaleway::workflow::{Approval, Delivery, RemoteState, Resolution, WorkflowError};
use cloud_sdk_scaleway::{
    messaging::FaultKind,
    queues::{PurgeQueue, QueueUrl},
};
use core::cell::Cell;

fn queue() -> QueueUrl {
    ok(QueueUrl::parse(
        scope(),
        &format!("https://sqs.mnq.fr-par.scaleway.com/{OWNER}/jobs"),
    ))
}

#[test]
fn cancel_before_first_poll_or_while_staging() -> Result<(), Error> {
    for local in [false, true] {
        let scope = scope();
        let queue = queue();
        let mut audience = [0; 512];
        let owner = owner(&scope, Service::Sqs, &mut audience, None);
        let mut client = session(scope, Service::Sqs, &owner);
        let mut mock = Mock::new(
            &scope,
            Service::Sqs,
            envelope(Action::ReceiveMessage, Some("")),
        );
        mock.pending = true;
        let mut buffers = Buffers::new();
        let mut storage = [0; 512];
        let query = prepare(queues::receive(&queue), &mut storage);
        let first = next_nonce(&client)?;
        drop(client.submit_async(&mock, query, first, budget(), now, buffers.scratch()));
        assert_eq!(mock.calls(), 0);
        buffers.cleared();
        let unpolled = client.last_submission().ok_or(Error::Response)?;
        assert_eq!(unpolled.nonce, 1);
        assert_eq!(unpolled.completion, Completion::Cancelled);
        assert_eq!(unpolled.phase, DeliveryPhase::NotSent);
        assert_eq!(owner.status().1, CredentialAttemptStatus::Open);
        let mut cx = Context::from_waker(Waker::noop());
        let query = prepare(queues::receive(&queue), &mut storage);
        let staged = next_nonce(&client)?;
        if local {
            let f =
                client.submit_local_async(&mock, query, staged, budget(), now, buffers.scratch());
            assert!(pin!(f).poll(&mut cx).is_pending());
        } else {
            let f = client.submit_async(&mock, query, staged, budget(), now, buffers.scratch());
            assert!(pin!(f).poll(&mut cx).is_pending());
        }
        buffers.cleared();
        assert_eq!(storage, [0; 512]);
        assert_eq!(mock.calls(), 1);
        assert_eq!(owner.status().1, CredentialAttemptStatus::Rejected);
        let record = client.last_submission().ok_or(Error::Response)?;
        assert_eq!(record.nonce, 2);
        assert_eq!(record.phase, DeliveryPhase::PossiblySent);
        assert_eq!(record.completion, Completion::Cancelled);
        assert!(record.needs_reconciliation());
        let retry = next_nonce(&client)?;
        let query = prepare(queues::receive(&queue), &mut storage);
        assert_eq!(
            client
                .submit_blocking(&mock, query, retry, budget(), now, buffers.scratch())
                .err(),
            Some(Error::PendingReconciliation)
        );
        assert_eq!(
            client.acknowledge_reconciliation(Action::PurgeQueue, staged, Resolution::Applied),
            Err(Error::Mismatch)
        );
        assert_eq!(
            client.acknowledge_reconciliation(Action::ReceiveMessage, first, Resolution::Applied),
            Err(Error::Mismatch)
        );
        client.acknowledge_reconciliation(Action::ReceiveMessage, staged, Resolution::Applied)?;
        assert_eq!(
            client.last_submission().ok_or(Error::Response)?.delivery,
            Delivery::Reconciled(Resolution::Applied)
        );
        assert_eq!(client.high_water_mark(), 2);
        let query = prepare(queues::receive(&queue), &mut storage);
        assert!(matches!(
            client.submit_blocking(&mock, query, retry, budget(), now, buffers.scratch()),
            Err(Error::Credential(_))
        ));
        assert_eq!(client.high_water_mark(), 3);
        assert_eq!(mock.calls(), 1);
    }
    Ok(())
}

#[test]
fn first_poll_cancel_and_small_header_storage_are_not_sent() -> Result<(), Error> {
    let scope = scope();
    let queue = queue();
    let mut audience = [0; 512];
    let owner = owner(&scope, Service::Sqs, &mut audience, None);
    let mut client = session(scope, Service::Sqs, &owner);
    let mock = Mock::new(&scope, Service::Sqs, String::new());
    let mut buffers = Buffers::new();
    let mut storage = [0; 512];
    let sequence = Cell::new(0_usize);
    let probe = || {
        let index = sequence.get();
        sequence.set(index.saturating_add(1));
        Observation {
            cancelled: index == 3,
            ..now()
        }
    };
    let query = prepare(queues::receive(&queue), &mut storage);
    let nonce = next_nonce(&client)?;
    let reply =
        ready(client.submit_local_async(&mock, query, nonce, budget(), probe, buffers.scratch()));
    assert_eq!(reply.err(), Some(Error::Cancelled));
    assert_eq!(client.high_water_mark(), 1);
    assert_eq!(
        client.last_submission().ok_or(Error::Response)?.phase,
        DeliveryPhase::NotSent
    );
    assert_eq!(owner.status().1, CredentialAttemptStatus::Open);
    let mut small = [3; 139];
    let scratch = Scratch {
        headers: &mut small,
        body: &mut buffers.body,
    };
    let query = prepare(queues::receive(&queue), &mut storage);
    assert_eq!(
        client
            .submit_blocking(&mock, query, next_nonce(&client)?, budget(), now, scratch)
            .err(),
        Some(Error::Limit)
    );
    assert_eq!(client.high_water_mark(), 2);
    assert_eq!(small, [0; 139]);
    assert_eq!(mock.calls(), 0);
    Ok(())
}

#[test]
fn cooperative_stop_and_clock_regression() -> Result<(), Error> {
    for after in [0, 1, 2] {
        let scope = scope();
        let queue = queue();
        let mut audience = [0; 512];
        let owner = owner(&scope, Service::Sqs, &mut audience, None);
        let mut client = session(scope, Service::Sqs, &owner);
        let mock = Mock::new(&scope, Service::Sqs, String::new());
        let calls = Cell::new(0_usize);
        let probe = || {
            let n = calls.get();
            calls.set(n.saturating_add(1));
            if n != after {
                return now();
            }
            match after {
                0 => Observation {
                    cancelled: true,
                    ..now()
                },
                1 => Observation {
                    monotonic: CredentialTimestamp::from_seconds(9),
                    ..now()
                },
                _ => Observation {
                    utc: UnixTime::from_seconds(NOW.saturating_add(6)),
                    ..now()
                },
            }
        };
        let mut buffers = Buffers::new();
        let mut storage = [0; 512];
        let query = prepare(queues::receive(&queue), &mut storage);
        let nonce = next_nonce(&client)?;
        let result =
            client.submit_blocking(&mock, query, nonce, budget(), probe, buffers.scratch());
        assert_eq!(client.high_water_mark(), 1);
        assert_eq!(
            result.err(),
            Some(if after == 0 {
                Error::Cancelled
            } else {
                Error::Deadline
            })
        );
        assert_eq!(owner.status().1, CredentialAttemptStatus::Open);
        assert_eq!(
            client.last_submission().ok_or(Error::Response)?.phase,
            DeliveryPhase::NotSent
        );
        assert_eq!(mock.calls(), 0);
        buffers.cleared();
    }
    Ok(())
}

#[test]
fn pending_poll_stopped_by_cancel_or_timeout() -> Result<(), Error> {
    for cancel in [true, false] {
        let scope = scope();
        let queue = queue();
        let mut audience = [0; 512];
        let owner = owner(&scope, Service::Sqs, &mut audience, None);
        let mut client = session(scope, Service::Sqs, &owner);
        let mut mock = Mock::new(&scope, Service::Sqs, "partial".into());
        mock.pending = true;
        let mut buffers = Buffers::new();
        let mut storage = [0; 512];
        let stop = Cell::new(false);
        let probe = || {
            if !stop.get() {
                now()
            } else {
                Observation {
                    monotonic: CredentialTimestamp::from_seconds(40),
                    cancelled: cancel,
                    ..now()
                }
            }
        };
        {
            let query = prepare(queues::receive(&queue), &mut storage);
            let mut future = pin!(client.submit_local_async(
                &mock,
                query,
                next_nonce(&client)?,
                budget(),
                probe,
                buffers.scratch()
            ));
            let mut cx = Context::from_waker(Waker::noop());
            assert!(future.as_mut().poll(&mut cx).is_pending());
            stop.set(true);
            let Poll::Ready(result) = future.as_mut().poll(&mut cx) else {
                return Err(Error::Transport);
            };
            assert_eq!(
                result.err(),
                Some(if cancel {
                    Error::Cancelled
                } else {
                    Error::Deadline
                })
            );
        }
        assert_eq!(mock.calls(), 1);
        assert_eq!(client.high_water_mark(), 1);
        assert_eq!(owner.status().1, CredentialAttemptStatus::Rejected);
        assert!(
            client
                .last_submission()
                .ok_or(Error::Response)?
                .needs_reconciliation()
        );
        buffers.cleared();
        assert_eq!(storage, [0; 512]);
    }
    Ok(())
}

#[test]
fn transport_classification_and_auth_rejection() -> Result<(), Error> {
    for (failure, phase, status, rejected) in [
        (
            TransportFailure::not_sent(()),
            DeliveryPhase::NotSent,
            None,
            false,
        ),
        (
            TransportFailure::unknown(()),
            DeliveryPhase::PossiblySent,
            None,
            true,
        ),
        (
            TransportFailure::response_started_with_status(
                StatusCode::new(401).ok_or(Error::Invalid)?,
                (),
            ),
            DeliveryPhase::ResponseStarted,
            Some(401),
            true,
        ),
        (
            TransportFailure::response_started_with_status(
                StatusCode::new(503).ok_or(Error::Invalid)?,
                (),
            ),
            DeliveryPhase::ResponseStarted,
            Some(503),
            false,
        ),
    ] {
        let scope = scope();
        let queue = queue();
        let mut audience = [0; 512];
        let owner = owner(&scope, Service::Sqs, &mut audience, None);
        let mut client = session(scope, Service::Sqs, &owner);
        let mut mock = Mock::new(&scope, Service::Sqs, String::new());
        mock.failure = Some(failure);
        let mut buffers = Buffers::new();
        let mut storage = [0; 512];
        let query = prepare(PurgeQueue { queue: &queue }, &mut storage);
        assert_eq!(
            send(client.submit_async(
                &mock,
                query,
                next_nonce(&client)?,
                budget_for(Action::PurgeQueue),
                now,
                buffers.scratch()
            ))
            .err(),
            Some(Error::Transport)
        );
        let record = client.last_submission().ok_or(Error::Response)?;
        assert_eq!(record.nonce, 1);
        assert_eq!(record.phase, phase);
        assert_eq!(record.status, status);
        assert_eq!(
            record.needs_reconciliation(),
            phase != DeliveryPhase::NotSent
        );
        assert_eq!(
            owner.status().1 == CredentialAttemptStatus::Rejected,
            rejected
        );
        assert_eq!(mock.calls(), 1);
        buffers.cleared();
    }
    Ok(())
}

#[test]
fn committed_response_is_rechecked_before_exposing_values() -> Result<(), Error> {
    for (status, media, header, cause) in [
        (200, "application/json", None, Error::MediaType),
        (200, "text/xml", Some("location"), Error::MediaType),
        (200, "", None, Error::MediaType),
        (301, "text/xml", None, Error::Status(301)),
        (
            403,
            "text/xml",
            None,
            Error::Service(cloud_sdk_scaleway::messaging::Fault {
                status: 403,
                kind: FaultKind::Denied,
                sender: true,
            }),
        ),
    ] {
        let scope = scope();
        let queue = queue();
        let mut audience = [0; 512];
        let owner = owner(&scope, Service::Sqs, &mut audience, None);
        let mut client = session(scope, Service::Sqs, &owner);
        let error = r#"<ErrorResponse xmlns="http://queue.amazonaws.com/doc/2012-11-05/"><Error><Type>Sender</Type><Code>AccessDeniedException</Code><Message>private</Message></Error><RequestId>id</RequestId></ErrorResponse>"#;
        let mut mock = Mock::new(
            &scope,
            Service::Sqs,
            if status == 403 {
                error.into()
            } else {
                envelope(Action::PurgeQueue, None)
            },
        );
        mock.status = StatusCode::new(status).ok_or(Error::Invalid)?;
        mock.media = media;
        mock.header = header;
        let mut buffers = Buffers::new();
        let mut storage = [0; 512];
        let query = prepare(PurgeQueue { queue: &queue }, &mut storage);
        let result = client.submit_blocking(
            &mock,
            query,
            next_nonce(&client)?,
            budget_for(Action::PurgeQueue),
            now,
            buffers.scratch(),
        );
        assert_eq!(result.err(), Some(cause));
        let record = client.last_submission().ok_or(Error::Response)?;
        assert_eq!(record.nonce, 1);
        assert_eq!(record.phase, DeliveryPhase::ResponseStarted);
        assert_eq!(record.status, Some(status));
        assert!(record.needs_reconciliation());
        assert_eq!(
            owner.status().1 == CredentialAttemptStatus::Rejected,
            status == 403
        );
        assert_eq!(mock.calls(), 1);
        buffers.cleared();
    }
    Ok(())
}

#[test]
fn c13_rejects_an_understated_or_stale_review_before_credentials() -> Result<(), Error> {
    let scope = scope();
    let queue = queue();
    let mut audience = [0; 512];
    let owner = owner(&scope, Service::Sqs, &mut audience, None);
    let mut client = session(scope, Service::Sqs, &owner);
    let mock = Mock::new(&scope, Service::Sqs, String::new());
    let mut buffers = Buffers::new();
    let mut storage = [0; 512];
    let purge = || budget_for(Action::PurgeQueue);
    for (limits, expected) in [
        (budget(), WorkflowError::WrongApproval),
        (
            Budget {
                approval: Approval::Destructive,
                ..purge()
            },
            WorkflowError::WrongApproval,
        ),
        (
            Budget {
                remote: RemoteState::Unchecked,
                ..purge()
            },
            WorkflowError::Precondition,
        ),
        (
            Budget {
                remote: RemoteState::Unsatisfied,
                ..purge()
            },
            WorkflowError::Precondition,
        ),
        (
            Budget {
                remote: RemoteState::NoChange,
                ..purge()
            },
            WorkflowError::NoChange,
        ),
    ] {
        let nonce = client.high_water_mark().saturating_add(1);
        let query = prepare(PurgeQueue { queue: &queue }, &mut storage);
        let result = send(client.submit_async(&mock, query, nonce, limits, now, buffers.scratch()));
        assert_eq!(result.err(), Some(Error::Workflow(expected)));
        assert_eq!(
            client.last_submission().ok_or(Error::Response)?.delivery,
            Delivery::Unattempted
        );
        assert_eq!(client.high_water_mark(), nonce);
        assert_eq!(owner.status().1, CredentialAttemptStatus::Open);
        buffers.cleared();
        assert_eq!(storage, [0; 512]);
    }
    assert_eq!(mock.calls(), 0);
    Ok(())
}

#[test]
fn failed_xml_after_checked_billable_inspection_still_locks_the_stream() -> Result<(), Error> {
    use cloud_sdk_scaleway::queues::ListQueues;
    let scope = scope();
    let mut audience = [0; 512];
    let owner = owner(&scope, Service::Sqs, &mut audience, None);
    let mut client = session(scope, Service::Sqs, &owner);
    let mock = Mock::new(&scope, Service::Sqs, "<ListQueuesResponse>".into());
    let mut storage = [0; 256];
    let mut buffers = Buffers::new();
    let query = prepare(ListQueues { prefix: None }, &mut storage);
    let submitted = next_nonce(&client)?;
    let result =
        ready(client.submit_local_async(&mock, query, submitted, budget(), now, buffers.scratch()));
    assert!(result.is_err());
    let record = client.last_submission().ok_or(Error::Response)?;
    assert_eq!(record.nonce, 1);
    assert_eq!(record.delivery, Delivery::Checked);
    assert_eq!(record.completion, Completion::Failed);
    assert!(record.needs_reconciliation());
    let again = prepare(ListQueues { prefix: None }, &mut storage);
    let retry = next_nonce(&client)?;
    assert_eq!(
        client
            .submit_blocking(&mock, again, retry, budget(), now, buffers.scratch())
            .err(),
        Some(Error::PendingReconciliation)
    );
    client.acknowledge_reconciliation(Action::ListQueues, submitted, Resolution::NotApplied)?;
    assert_eq!(client.high_water_mark(), 1);
    assert_eq!(mock.calls(), 1);
    buffers.cleared();
    Ok(())
}
