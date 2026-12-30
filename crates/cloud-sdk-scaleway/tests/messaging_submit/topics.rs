use super::*;
use cloud_sdk_scaleway::{
    messaging::{Deduplication, Entry, Message, Outcome, QueueArn},
    topics::*,
    workflow::{Delivery, Resolution, WorkflowError},
};

const SUFFIX: &str = "99999999-2222-4333-8444-555555555555";

fn arn(name: &str) -> String {
    format!("arn:scw:sns:fr-par:{OWNER}:{name}")
}

fn publication(body: &str) -> Publication<'_> {
    Publication {
        message: Message {
            body,
            attributes: &[],
            deduplication: Deduplication::ContentBased,
        },
        subject: Some("Status"),
    }
}

#[test]
fn management_publish_and_subscription_lifecycle_in_all_modes() -> Result<(), Error> {
    let scope = scope();
    let mut audience = [0; 512];
    let owner = owner(&scope, Service::Sns, &mut audience, None);
    let mut client = session(scope, Service::Sns, &owner);
    let name = "activity.fifo";
    let identity = arn(name);
    let topic_xml = format!("<TopicArn>{identity}</TopicArn>");
    let topic = exercise(
        &mut client,
        || CreateTopic {
            name,
            settings: TopicSettings {
                fifo: Some(true),
                content_based_deduplication: Some(true),
            },
        },
        Some(&topic_xml),
    )?;
    assert_eq!(topic.as_str(), identity);
    let topics = format!("<Topics><member>{topic_xml}</member></Topics>");
    let listed = exercise(&mut client, || ListTopics, Some(&topics))?;
    assert_eq!(listed.first(), Some(&topic));
    let attr = format!(
        "<Attributes><entry><key>Owner</key><value>{OWNER}</value></entry><entry><key>SubscriptionsConfirmed</key><value>4</value></entry><entry><key>TopicArn</key><value>{identity}</value></entry></Attributes>"
    );
    let attributes = exercise(
        &mut client,
        || GetTopicAttributes { topic: &topic },
        Some(&attr),
    )?;
    assert_eq!(attributes.confirmed, Some(4));
    assert_eq!(attributes.topic.as_ref(), Some(&topic));
    exercise(
        &mut client,
        || SetTopicAttributes {
            topic: &topic,
            content_based_deduplication: true,
        },
        None,
    )?;
    let sent = exercise(
        &mut client,
        || Publish {
            topic: &topic,
            publication: publication("message + &"),
        },
        Some("<MessageId>sent-id</MessageId>"),
    )?;
    assert!(sent.message_id.with_text(|s| s == "sent-id"));
    let entries = [
        Entry {
            id: "retry",
            value: publication("first"),
        },
        Entry {
            id: "ok",
            value: publication("second"),
        },
    ];
    let batch = exercise(
        &mut client,
        || PublishBatch {
            topic: &topic,
            entries: &entries,
        },
        Some(concat!(
            "<Successful><member><Id>ok</Id><MessageId>m2</MessageId><SequenceNumber>1</SequenceNumber></member></Successful>",
            "<Failed><member><Id>retry</Id><SenderFault>false</SenderFault><Code>InternalError</Code></member></Failed>"
        )),
    )?;
    assert!(!batch.all_succeeded());
    assert!(matches!(batch.get("retry"), Some(Outcome::Failed(error)) if !error.sender_fault));
    assert!(
        matches!(batch.get("ok"), Some(Outcome::Success(value)) if value.sequence_number == Some(1))
    );

    let pending = exercise(
        &mut client,
        || Subscribe {
            topic: &topic,
            endpoint: Endpoint::Http("http://notify.example/events"),
            return_subscription_arn: Some(false),
        },
        Some("<SubscriptionArn>pending confirmation</SubscriptionArn>"),
    )?;
    assert_eq!(pending, SubscriptionIdentity::Pending);
    let subscription_xml = format!("<SubscriptionArn>{identity}:{SUFFIX}</SubscriptionArn>");
    let subscription = exercise(
        &mut client,
        || ConfirmSubscription {
            topic: &topic,
            token: "fixture+token/one",
        },
        Some(&subscription_xml),
    )?;
    assert_eq!(subscription.as_str(), format!("{identity}:{SUFFIX}"));
    exercise(
        &mut client,
        || GetSubscriptionAttributes {
            subscription: &subscription,
        },
        Some("<Attributes/>"),
    )?;
    let listing = format!(
        "<Subscriptions><member>{subscription_xml}<Owner>{OWNER}</Owner><Protocol>http</Protocol><Endpoint>http://notify.example/events</Endpoint>{topic_xml}</member></Subscriptions>"
    );
    let listed = exercise(&mut client, || ListSubscriptions, Some(&listing))?;
    assert_eq!(listed.len(), 1);
    let filtered = exercise(
        &mut client,
        || ListSubscriptionsByTopic { topic: &topic },
        Some(&listing),
    )?;
    assert!(filtered.first().is_some_and(|s| s.topic == topic));
    let mut storage = [0; 512];
    let action = Action::SetSubscriptionAttributes;
    let intent = Intent::new(scope, action, action.effect())?;
    let setter = SetSubscriptionAttributes {
        subscription: &subscription,
        attribute: SubscriptionAttribute::FilterPolicy,
    };
    assert!(matches!(
        setter.prepare(intent, &mut storage),
        Err(Error::Unsupported)
    ));
    assert_eq!(storage, [0; 512]);
    exercise(
        &mut client,
        || Unsubscribe {
            subscription: &subscription,
        },
        None,
    )?;
    exercise(&mut client, || DeleteTopic { topic: &topic }, None)?;
    assert_eq!(client.high_water_mark(), 39);
    witness::confirm(include_str!("topics.tsv"));
    Ok(())
}

#[test]
fn topic_signature_scope_approval_and_auth_failure() -> Result<(), Error> {
    let scope = scope();
    let mut audience = [0; 512];
    let owner = owner(&scope, Service::Sns, &mut audience, None);
    let mut client = session(scope, Service::Sns, &owner);
    let mut storage = [0; 512];
    let mut buffers = Buffers::new();
    let mut mock = Mock::new(
        &scope,
        Service::Sns,
        envelope(Action::ListTopics, Some("<Topics/>")),
    );
    // Independent scripts/check_scaleway_signing.py oracle on synthetic C7 credentials.
    mock.signature = Some("87d5f0c3494e4041bf034e8fe619ab263d61047da4aadf3584103331ddabda48");
    client.submit_blocking(
        &mock,
        prepare(ListTopics, &mut storage),
        next_nonce(&client)?,
        budget(),
        now,
        buffers.scratch(),
    )?;
    assert_eq!(client.high_water_mark(), 1);
    mock.signature = None;
    let topic = TopicArn::parse(scope, &arn("events"))?;
    let result = ready(client.submit_local_async(
        &mock,
        prepare(DeleteTopic { topic: &topic }, &mut storage),
        next_nonce(&client)?,
        budget(),
        now,
        buffers.scratch(),
    ));
    assert_eq!(
        result.err(),
        Some(Error::Workflow(WorkflowError::WrongApproval))
    );
    assert_eq!(client.high_water_mark(), 2);
    let wrong = Mock::new(&scope, Service::Sqs, String::new());
    let result = client.submit_blocking(
        &wrong,
        prepare(ListTopics, &mut storage),
        next_nonce(&client)?,
        budget(),
        now,
        buffers.scratch(),
    );
    assert_eq!(result.err(), Some(Error::Scope));
    assert_eq!(client.high_water_mark(), 3);
    assert_eq!(wrong.calls(), 0);
    assert_eq!(mock.calls(), 1);
    let denied = StatusCode::new(401).ok_or(Error::Invalid)?;
    mock.failure = Some(TransportFailure::response_started_with_status(denied, ()));
    let query = prepare(
        ConfirmSubscription {
            topic: &topic,
            token: "private-fixture",
        },
        &mut storage,
    );
    let nonce = next_nonce(&client)?;
    let result = send(client.submit_async(&mock, query, nonce, budget(), now, buffers.scratch()));
    assert_eq!(result.err(), Some(Error::Transport));
    assert_eq!(client.high_water_mark(), 4);
    assert_eq!(mock.calls(), 2);
    assert_eq!(storage, [0; 512]);
    buffers.cleared();
    let record = client.last_submission().ok_or(Error::Response)?;
    assert_eq!(record.status, Some(401));
    assert_eq!(
        record.delivery,
        Delivery::Failed(DeliveryPhase::ResponseStarted)
    );
    assert!(record.needs_reconciliation());
    assert_eq!(owner.status().1, CredentialAttemptStatus::Rejected);
    Ok(())
}

#[test]
fn cancelled_confirmation_cannot_auto_replay() -> Result<(), Error> {
    let scope = scope();
    let mut audience = [0; 512];
    let owner = owner(&scope, Service::Sns, &mut audience, None);
    let mut client = session(scope, Service::Sns, &owner);
    let mut storage = [0; 512];
    let mut buffers = Buffers::new();
    let mut mock = Mock::new(&scope, Service::Sns, "partial".into());
    mock.pending = true;
    let topic = TopicArn::parse(scope, &arn("events"))?;
    let confirm = || ConfirmSubscription {
        topic: &topic,
        token: "secret-fixture",
    };
    let submitted = next_nonce(&client)?;
    {
        let query = prepare(confirm(), &mut storage);
        assert!(!format!("{query:?}").contains("secret-fixture"));
        let mut future = pin!(client.submit_local_async(
            &mock,
            query,
            submitted,
            budget(),
            now,
            buffers.scratch()
        ));
        assert!(
            future
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
    }
    let record = client.last_submission().ok_or(Error::Response)?;
    assert_eq!(record.nonce, 1);
    assert_eq!(record.completion, Completion::Cancelled);
    assert_eq!(
        record.delivery,
        Delivery::Failed(DeliveryPhase::PossiblySent)
    );
    assert!(record.needs_reconciliation());
    let result = client.submit_blocking(
        &mock,
        prepare(confirm(), &mut storage),
        next_nonce(&client)?,
        budget(),
        now,
        buffers.scratch(),
    );
    assert_eq!(result.err(), Some(Error::PendingReconciliation));
    client.acknowledge_reconciliation(
        Action::ConfirmSubscription,
        submitted,
        Resolution::Applied,
    )?;
    assert_eq!(client.high_water_mark(), 1);
    assert_eq!(mock.calls(), 1);
    assert_eq!(owner.status().1, CredentialAttemptStatus::Rejected);
    assert_eq!(storage, [0; 512]);
    buffers.cleared();
    Ok(())
}

#[test]
fn canonical_project_prefix_and_service_specific_lengths() -> Result<(), Error> {
    for name in ["a".repeat(256), format!("{}.fifo", "x".repeat(251))] {
        let topic = TopicArn::parse(scope(), &arn(&name))?;
        let subscription = format!("{}:{SUFFIX}", topic.as_str());
        assert_eq!(
            SubscriptionArn::parse(scope(), &subscription)?.as_str(),
            subscription
        );
        assert_eq!(topic.name(), name);
    }
    for bad in [
        arn(&"x".repeat(257)),
        arn("events").replace(OWNER, PROJECT),
        arn("events").replace(OWNER, &format!("project-{SUFFIX}")),
        arn("events").replace("fr-par", "nl-ams"),
    ] {
        assert!(TopicArn::parse(scope(), &bad).is_err());
    }
    let queue = arn(&"q".repeat(81)).replace("sns", "sqs");
    assert!(QueueArn::parse(scope(), &queue).is_err());
    Ok(())
}
