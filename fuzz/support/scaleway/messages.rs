//! SQS/SNS scope and typed Query results. Prepared bytes never leave the process.
use cloud_sdk_scaleway::{
    messaging::{Error, Intent, Operation, QueueArn, Region, Scope},
    queues::{
        AttributeName, GetQueueAttributes, ListQueues, MessageField, QueueUrl, ReceiveMessage,
        ReceivedValue,
    },
    topics::{
        ListSubscriptions, ListTopics, ObservedEndpoint, SubscriptionArn, SubscriptionIdentity,
        TopicArn,
    },
};

const PROJECT: &str = "11111111-2222-4333-8444-555555555555";
const SQS: &str =
    "https://sqs.mnq.fr-par.scaleway.com/project-11111111-2222-4333-8444-555555555555/";
const SNS: &str = "arn:scw:sns:fr-par:project-11111111-2222-4333-8444-555555555555:";

fn scope() -> Scope {
    Scope::new(Region::FrPar, PROJECT).expect("fixture")
}

fn reply<T: Operation>(op: T, prefix: &[u8], status: u16, data: &[u8]) -> Result<T::Output, Error> {
    let mut buffer = [0xa5; 1024];
    let intent = Intent::new(scope(), T::ACTION, T::ACTION.effect()).expect("selected action");
    let request = op.prepare(intent, &mut buffer).expect("fixed request");
    assert_eq!(request.target(), "/");
    assert_eq!(request.method(), cloud_sdk::Method::Post);
    assert!(request.body().starts_with(prefix));
    let decoded = request.decode(status, "text/xml; charset=UTF-8", data);
    assert!(buffer.iter().all(|v| *v == 0));
    decoded.map(|r| r.value)
}

fn redrive(text: &str) -> bool {
    if text.len() > 2048 || text.contains(['<', '&']) {
        return false;
    }
    let queue = QueueUrl::parse(scope(), &format!("{SQS}Work")).expect("queue");
    let body = format!(
        "<GetQueueAttributesResponse xmlns=\"http://queue.amazonaws.com/doc/2012-11-05/\">\
         <GetQueueAttributesResult><Attribute><Name>RedrivePolicy</Name><Value>{text}</Value>\
         </Attribute></GetQueueAttributesResult><ResponseMetadata><RequestId>fixture</RequestId>\
         </ResponseMetadata></GetQueueAttributesResponse>"
    );
    let op = GetQueueAttributes {
        queue: &queue,
        names: &[AttributeName::RedrivePolicy],
    };
    let Ok(result) = reply(
        op,
        b"Action=GetQueueAttributes&Version=2012-11-05&",
        200,
        body.as_bytes(),
    ) else {
        return false;
    };
    let Some(policy) = result.redrive else {
        return false;
    };
    assert_eq!(policy.dead_letter.scope(), scope());
    assert_ne!(policy.dead_letter.name(), "Work");
    assert!((1..=1000).contains(&policy.max_receive_count));
    true
}

fn delivery(data: &[u8]) -> bool {
    let queue = QueueUrl::parse(scope(), &format!("{SQS}Work.fifo")).expect("queue");
    let op = ReceiveMessage {
        queue: &queue,
        system: &[MessageField::All],
        attributes: &["All"],
        max_messages: Some(2),
        wait_seconds: Some(0),
    };
    let Ok(items) = reply(op, b"Action=ReceiveMessage&Version=2012-11-05&", 200, data) else {
        return false;
    };
    assert!(items.len() <= 2);
    for (i, item) in items.iter().enumerate() {
        assert_eq!(format!("{:?}", item.receipt), "Receipt([redacted])");
        assert!(!format!("{item:?}").contains("scw-marker"));
        assert!(
            item.receipt
                .with_handle(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic()))
        );
        assert!(items[..i].iter().all(|earlier| {
            earlier
                .receipt
                .with_handle(|a| item.receipt.with_handle(|b| a != b))
        }));
        let Ok(item) = &item.message else {
            continue;
        };
        assert!(item.body.with_text(|s| !s.is_empty()));
        assert_eq!(item.body_md5.as_hex().len(), 32);
        assert!(item.attributes.len() <= 10);
        for attr in &item.attributes {
            if let ReceivedValue::BinaryBase64(value) = &attr.value {
                assert!(value.with_text(|v| v.is_ascii() && v.len().is_multiple_of(4)));
            }
        }
    }
    // A recoverable receipt does not mean the payload passed validation.
    items.iter().all(|delivery| delivery.message.is_ok())
}

fn subscriptions(data: &[u8]) -> bool {
    let Ok(entries) = reply(
        ListSubscriptions,
        b"Action=ListSubscriptions&Version=2010-03-31",
        200,
        data,
    ) else {
        return false;
    };
    assert!(entries.len() <= 1000);
    for entry in entries {
        assert_eq!(entry.topic.scope(), scope());
        assert!(entry.owner.with_text(|s| scope().owns(s)));
        match entry.identity {
            SubscriptionIdentity::Assigned(a) => assert_eq!(a.topic(), &entry.topic),
            SubscriptionIdentity::Pending => {
                assert!(matches!(entry.endpoint, ObservedEndpoint::Http(_)))
            }
            SubscriptionIdentity::Deleted => {}
        }
        if let ObservedEndpoint::Queue(q) = entry.endpoint {
            assert_eq!(q.scope(), scope());
        }
    }
    true
}

pub fn exercise(data: &[u8]) -> bool {
    if data.starts_with(b"<ReceiveMessageResponse") {
        return delivery(data);
    }
    if data.starts_with(b"<ListSubscriptionsResponse") {
        return subscriptions(data);
    }
    let q = b"Action=ListQueues&Version=2012-11-05";
    let t = b"Action=ListTopics&Version=2010-03-31";
    let list = || ListQueues { prefix: None };
    if let Ok(queues) = reply(list(), q, 200, data) {
        for queue in queues {
            assert_eq!(queue.scope(), scope());
            assert_eq!(queue.as_str(), format!("{SQS}{}", queue.name()));
        }
        assert!(reply(ListTopics, t, 200, data).is_err());
        return true;
    }
    if let Ok(topics) = reply(ListTopics, t, 200, data) {
        for topic in topics {
            assert_eq!(topic.scope(), scope());
            assert_eq!(topic.as_str(), format!("{SNS}{}", topic.name()));
        }
        return true;
    }
    if let Err(Error::Service(fault)) = reply(list(), q, 400, data) {
        assert_eq!(fault.status, 400);
        return true;
    }
    let Ok(s) = core::str::from_utf8(data) else {
        return false;
    };
    if s.starts_with('{') {
        return redrive(s);
    }
    let other = Scope::new(Region::NlAms, PROJECT).expect("region");
    if let Ok(queue) = QueueUrl::parse(scope(), s) {
        assert!(QueueUrl::parse(other, s).is_err());
        assert_eq!(queue.as_str(), format!("{SQS}{}", queue.name()));
        return true;
    }
    if let Ok(topic) = TopicArn::parse(scope(), s) {
        assert!(TopicArn::parse(other, s).is_err());
        assert_eq!(topic.as_str(), format!("{SNS}{}", topic.name()));
        return true;
    }
    if let Ok(subscription) = SubscriptionArn::parse(scope(), s) {
        assert!(SubscriptionArn::parse(other, s).is_err());
        assert_eq!(subscription.topic().scope(), scope());
        assert_eq!(subscription.as_str(), s);
        return true;
    }
    if let Ok(queue) = QueueArn::parse(scope(), s) {
        assert_eq!(queue.as_str(), s);
        assert!(QueueArn::parse(other, s).is_err());
        return true;
    }
    false
}
