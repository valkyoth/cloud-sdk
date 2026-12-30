use super::*;
use cloud_sdk_scaleway::{
    messaging::{Entry, Message},
    queues::{
        AttributeName, ChangeMessageVisibility, ChangeMessageVisibilityBatch, CreateQueue,
        DeleteMessage, DeleteMessageBatch, DeleteQueue, GetQueueAttributes, GetQueueUrl,
        ListQueues, PurgeQueue, QueueSettings, QueueUrl, ReceiveMessage, SendMessage,
        SendMessageBatch, SetQueueAttributes, Visibility, VisibilityChange,
    },
};

#[test]
fn every_queue_action_signed_and_submitted_in_three_modes() -> Result<(), Error> {
    let scope = scope();
    let mut binding = [0; 512];
    let owner = owner(&scope, Service::Sqs, &mut binding, None);
    let mut session = session(scope, Service::Sqs, &owner);
    let url = format!("<QueueUrl>https://sqs.mnq.fr-par.scaleway.com/{OWNER}/jobs</QueueUrl>");
    let created = exercise(
        &mut session,
        || CreateQueue {
            name: "jobs",
            settings: QueueSettings::default(),
        },
        Some(&url),
    )?;
    let queue = &created;
    assert_eq!(
        exercise(
            &mut session,
            || GetQueueUrl {
                name: "jobs",
                owner: Some(OWNER)
            },
            Some(&url)
        )?,
        created
    );
    assert_eq!(
        exercise(&mut session, || ListQueues { prefix: None }, Some(&url))?.len(),
        1
    );
    let attr = "<Attribute><Name>VisibilityTimeout</Name><Value>30</Value></Attribute>";
    let seen = exercise(
        &mut session,
        || GetQueueAttributes {
            queue,
            names: &[AttributeName::VisibilityTimeout],
        },
        Some(attr),
    )?;
    exercise(
        &mut session,
        || SetQueueAttributes {
            queue,
            settings: QueueSettings {
                visibility_timeout: Some(30),
                ..Default::default()
            },
        },
        None,
    )?;
    let sent = "<MessageId>fixture-message</MessageId><MD5OfMessageBody>0123456789abcdef0123456789abcdef</MD5OfMessageBody>";
    let message = Message::standard("body &= content");
    exercise(&mut session, || SendMessage { queue, message }, Some(sent))?;
    let entries = [Entry {
        id: "id",
        value: message,
    }];
    let sent =
        format!("<SendMessageBatchResultEntry><Id>id</Id>{sent}</SendMessageBatchResultEntry>");
    assert!(
        exercise(
            &mut session,
            || SendMessageBatch {
                queue,
                entries: &entries
            },
            Some(&sent)
        )?
        .all_succeeded()
    );
    let msg = "<Message><MessageId>fixture-message</MessageId><MD5OfBody>0123456789abcdef0123456789abcdef</MD5OfBody><Body>body &amp;= content</Body><ReceiptHandle>fixture-handle</ReceiptHandle></Message>";
    let received = exercise(&mut session, || receive(queue), Some(msg))?;
    let receipt = &received.first().ok_or(Error::Response)?.receipt;
    let visibility = Visibility::Current(seen.visibility_timeout.as_ref().ok_or(Error::Response)?);
    exercise(
        &mut session,
        || ChangeMessageVisibility {
            queue,
            receipt,
            visibility,
        },
        None,
    )?;
    let changes = [Entry {
        id: "id",
        value: VisibilityChange {
            receipt,
            visibility: Some(Visibility::Release),
        },
    }];
    assert!(exercise(&mut session,||ChangeMessageVisibilityBatch{queue,entries:&changes},
        Some("<ChangeMessageVisibilityBatchResultEntry><Id>id</Id></ChangeMessageVisibilityBatchResultEntry>"))?.all_succeeded());
    exercise(&mut session, || DeleteMessage { queue, receipt }, None)?;
    let receipts = [Entry {
        id: "id",
        value: receipt,
    }];
    assert!(
        exercise(
            &mut session,
            || DeleteMessageBatch {
                queue,
                entries: &receipts
            },
            Some("<DeleteMessageBatchResultEntry><Id>id</Id></DeleteMessageBatchResultEntry>")
        )?
        .all_succeeded()
    );
    exercise(&mut session, || PurgeQueue { queue }, None)?;
    exercise(&mut session, || DeleteQueue { queue }, None)?;
    assert_eq!(session.high_water_mark(), 42);
    witness::confirm(include_str!("queues.tsv"));
    assert_eq!(owner.status().1, CredentialAttemptStatus::Open);
    Ok(())
}

pub(super) fn receive(queue: &QueueUrl) -> ReceiveMessage<'_> {
    ReceiveMessage {
        queue,
        system: &[],
        attributes: &[],
        max_messages: None,
        wait_seconds: Some(20),
    }
}

fn queue() -> QueueUrl {
    ok(QueueUrl::parse(
        scope(),
        &format!("https://sqs.mnq.fr-par.scaleway.com/{OWNER}/jobs"),
    ))
}

fn list() -> ListQueues<'static> {
    ListQueues { prefix: None }
}

// Admission spends the number even when the future never reaches the queue.
fn cancelled_list(session: &mut Session<'_>, mock: &Mock<'_>) -> Result<u64, Error> {
    let mut buffers = Buffers::new();
    let mut storage = [5; 512];
    let nonce = next_nonce(session)?;
    drop(session.submit_async(
        mock,
        prepare(list(), &mut storage),
        nonce,
        budget(),
        now,
        buffers.scratch(),
    ));
    let record = session.last_submission().ok_or(Error::Response)?;
    assert_eq!(record.nonce, nonce);
    assert_eq!(session.high_water_mark(), record.nonce);
    assert_eq!(record.phase, DeliveryPhase::NotSent);
    assert_eq!(record.completion, Completion::Cancelled);
    assert!(!record.needs_reconciliation());
    buffers.cleared();
    assert_eq!(storage, [0; 512]);
    Ok(record.nonce)
}

#[test]
fn independent_oracle_nonce_and_explicit_cost_window() -> Result<(), Error> {
    let scope = scope();
    let mut binding = [0; 512];
    let owner = owner(&scope, Service::Sqs, &mut binding, None);
    let mut mock = Mock::new(&scope, Service::Sqs, envelope(Action::ListQueues, Some("")));
    // scripts/check_scaleway_signing.py request(), fixture-only, 20231114T221320Z.
    mock.signature = Some("e9315161baf46055e7a595a3fad893a07618ac9b9f47ac91711aaf91a86af8c6");
    let mut buffers = Buffers::new();
    let mut storage = [0; 512];
    let exhausted = Session::new(scope, Service::Sqs, ALL, &owner, now().monotonic, u64::MAX)?;
    assert_eq!(next_nonce(&exhausted), Err(Error::Nonce));
    let (wrapped, overflow) = exhausted.high_water_mark().overflowing_add(1);
    assert!(overflow);

    // Resume at the last spent number and replay both ends of the old history.
    let (stale, checkpoint) = {
        let mut previous = session(scope, Service::Sqs, &owner);
        assert_eq!(previous.high_water_mark(), 0);
        let first = cancelled_list(&mut previous, &mock)?;
        let mut last = first;
        for expected in 2..=7 {
            last = cancelled_list(&mut previous, &mock)?;
            assert_eq!(last, expected);
        }
        (first, last)
    };
    assert_eq!(mock.calls(), 0);
    let mut session = Session::new(
        scope,
        Service::Sqs,
        ALL,
        &owner,
        now().monotonic,
        checkpoint,
    )?;
    assert_eq!(session.high_water_mark(), checkpoint);
    let invalid = [wrapped, stale, checkpoint];
    assert_eq!(invalid, [0, 1, 7]);
    for nonce in invalid {
        assert_eq!(
            session
                .submit_blocking(
                    &mock,
                    prepare(list(), &mut storage),
                    nonce,
                    budget(),
                    now,
                    buffers.scratch()
                )
                .err(),
            Some(Error::Nonce)
        );
        assert_eq!(session.high_water_mark(), 7);
    }
    assert!(session.last_submission().is_none());
    assert_eq!(mock.calls(), 0);
    let submitted = next_nonce(&session)?;
    assert!(
        session
            .submit_blocking(
                &mock,
                prepare(list(), &mut storage),
                submitted,
                budget(),
                now,
                buffers.scratch()
            )?
            .value
            .is_empty()
    );
    assert_eq!(session.high_water_mark(), 8);
    assert_eq!(session.generation(), owner.status().0);
    let record = session.last_submission().ok_or(Error::Response)?;
    assert_eq!(
        session
            .submit_blocking(
                &mock,
                prepare(list(), &mut storage),
                submitted,
                budget(),
                now,
                buffers.scratch()
            )
            .err(),
        Some(Error::Nonce)
    );
    assert_eq!(session.high_water_mark(), 8);
    assert_eq!(session.last_submission(), Some(record));
    assert_eq!(mock.calls(), 1);
    let queue = queue();
    for (limits, expected) in [
        (
            Budget {
                timeout_seconds: 20,
                ..budget()
            },
            Error::Deadline,
        ),
        (
            Budget {
                timeout_seconds: 61,
                ..budget()
            },
            Error::Deadline,
        ),
        (
            Budget {
                max_delay_seconds: 901,
                ..budget()
            },
            Error::Deadline,
        ),
        (
            Budget {
                request_bytes: 1,
                ..budget()
            },
            Error::Limit,
        ),
        (
            Budget {
                response_bytes: 4097,
                ..budget()
            },
            Error::Limit,
        ),
        (
            Budget {
                response_bytes: 0,
                ..budget()
            },
            Error::Limit,
        ),
    ] {
        let nonce = next_nonce(&session)?;
        assert_eq!(
            session
                .submit_blocking(
                    &mock,
                    prepare(receive(&queue), &mut storage),
                    nonce,
                    limits,
                    now,
                    buffers.scratch()
                )
                .err(),
            Some(expected)
        );
        assert_eq!(
            session.last_submission().ok_or(Error::Response)?.phase,
            DeliveryPhase::NotSent
        );
    }
    let no_wait = ReceiveMessage {
        wait_seconds: None,
        ..receive(&queue)
    };
    let nonce = next_nonce(&session)?;
    assert_eq!(
        session
            .submit_blocking(
                &mock,
                prepare(no_wait, &mut storage),
                nonce,
                Budget {
                    timeout_seconds: 20,
                    ..budget()
                },
                now,
                buffers.scratch()
            )
            .err(),
        Some(Error::Deadline)
    );
    for offset in [-1, 6, 60] {
        let late = || Observation {
            utc: cloud_sdk::authentication::UnixTime::from_seconds(
                NOW.saturating_add_signed(offset),
            ),
            ..now()
        };
        let nonce = next_nonce(&session)?;
        assert_eq!(
            session
                .submit_blocking(
                    &mock,
                    prepare(list(), &mut storage),
                    nonce,
                    budget(),
                    late,
                    buffers.scratch()
                )
                .err(),
            Some(Error::Deadline)
        );
    }
    assert_eq!(mock.calls(), 1);
    buffers.cleared();
    Ok(())
}

#[test]
fn account_product_origin_permissions_expiry_and_stale_generation() -> Result<(), Error> {
    let scope = scope();
    let mut binding = [0; 512];
    let mut credentials = owner(&scope, Service::Sqs, &mut binding, None);
    let mut mock = Mock::new(&scope, Service::Sqs, String::new());
    let mut buffers = Buffers::new();
    let mut storage = [0; 512];
    let other = Scope::new(Region::FrPar, "11111111-2222-4333-8444-666666666666")?;
    for (wrong, service) in [
        (other, Service::Sqs),
        (Scope::new(Region::NlAms, PROJECT)?, Service::Sqs),
        (scope, Service::Sns),
    ] {
        assert!(matches!(
            Session::new(wrong, service, ALL, &credentials, now().monotonic, 0),
            Err(Error::Credential(_))
        ));
    }
    let mut refused = Session::new(
        scope,
        Service::Sqs,
        Permissions::default(),
        &credentials,
        now().monotonic,
        0,
    )?;
    assert_eq!(
        refused
            .submit_blocking(
                &mock,
                prepare(list(), &mut storage),
                next_nonce(&refused)?,
                budget(),
                now,
                buffers.scratch()
            )
            .err(),
        Some(Error::Permission)
    );
    assert_eq!(refused.high_water_mark(), 1);
    let mut stream = session(scope, Service::Sqs, &credentials);
    mock.origin = scope.destination(Service::Sns)?.identity();
    assert_eq!(
        stream
            .submit_blocking(
                &mock,
                prepare(list(), &mut storage),
                next_nonce(&stream)?,
                budget(),
                now,
                buffers.scratch()
            )
            .err(),
        Some(Error::Scope)
    );
    assert_eq!(stream.high_water_mark(), 1);
    let mut changed = Mock::new(&scope, Service::Sqs, String::new());
    changed.switched = true;
    assert_eq!(
        stream
            .submit_blocking(
                &changed,
                prepare(list(), &mut storage),
                next_nonce(&stream)?,
                budget(),
                now,
                buffers.scratch()
            )
            .err(),
        Some(Error::Scope)
    );
    assert_eq!(stream.high_water_mark(), 2);
    assert_eq!(changed.calls(), 0);
    assert_eq!(credentials.status().1, CredentialAttemptStatus::Open);
    credentials
        .rotate(keys(), None, now().monotonic)
        .map_err(Error::Credential)?;
    mock.origin = scope.destination(Service::Sqs)?.identity();
    assert!(matches!(
        stream.submit_blocking(
            &mock,
            prepare(list(), &mut storage),
            next_nonce(&stream)?,
            budget(),
            now,
            buffers.scratch()
        ),
        Err(Error::Credential(_))
    ));
    assert_eq!(stream.high_water_mark(), 3);
    let mut short_binding = [0; 512];
    let short = owner(&scope, Service::Sqs, &mut short_binding, Some(29));
    let mut expiring = session(scope, Service::Sqs, &short);
    assert_eq!(
        expiring
            .submit_blocking(
                &mock,
                prepare(list(), &mut storage),
                next_nonce(&expiring)?,
                budget(),
                now,
                buffers.scratch()
            )
            .err(),
        Some(Error::Deadline)
    );
    assert_eq!(expiring.high_water_mark(), 1);
    assert_eq!(mock.calls(), 0);
    buffers.cleared();
    Ok(())
}
