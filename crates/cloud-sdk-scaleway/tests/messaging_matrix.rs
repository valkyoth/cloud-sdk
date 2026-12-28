//! C2 snapshot: product support tables (not the broader upstream AWS surface).
#![cfg(any(feature = "queues", feature = "topics"))]

use cloud_sdk::transport::DeliveryPhase;
use cloud_sdk_scaleway::{
    messaging::{
        Action, Direction, Effect, Permission,
        Support::{No as N, Partial as P, Unlisted, Yes as Y},
        Vocabulary,
    },
    wire::aws_query::Service,
};

#[test]
fn actions_permissions_and_ambiguous_delivery() {
    let mut seen = Vec::new();
    macro_rules! action {
        ($name:ident, $service:ident, $effect:ident, [$($permission:ident),*]) => {{
            let action = Action::$name;
            assert_eq!(action.name(), stringify!($name));
            assert_eq!(action.service(), Service::$service);
            assert_eq!(action.effect(), Effect::$effect);
            let permissions: &[Permission] = &[$(Permission::$permission,)*];
            assert_eq!(action.permissions(), permissions);
            assert_eq!(action.has_supported_input(), action != Action::SetSubscriptionAttributes);
            assert!(!action.requires_reconciliation(DeliveryPhase::NotSent));
            for phase in [DeliveryPhase::PossiblySent, DeliveryPhase::ResponseStarted] {
                assert_eq!(action.requires_reconciliation(phase), Effect::$effect != Effect::Inspect);
            }
            assert!(!seen.contains(&action));
            seen.push(action);
        }};
    }
    action!(CreateQueue, Sqs, Configure, [CanManage]);
    action!(ReceiveMessage, Sqs, Receive, [CanReceive]);
    action!(SendMessage, Sqs, Publish, [CanPublish]);
    action!(SendMessageBatch, Sqs, Publish, [CanPublish]);
    action!(ListQueues, Sqs, Inspect, [CanManage]);
    action!(DeleteMessage, Sqs, Acknowledge, [CanReceive]);
    action!(DeleteMessageBatch, Sqs, Acknowledge, [CanReceive]);
    action!(DeleteQueue, Sqs, Destroy, [CanManage]);
    action!(
        GetQueueUrl,
        Sqs,
        Inspect,
        [CanPublish, CanReceive, CanManage]
    );
    action!(
        GetQueueAttributes,
        Sqs,
        Inspect,
        [CanPublish, CanReceive, CanManage]
    );
    action!(SetQueueAttributes, Sqs, Configure, [CanManage]);
    action!(
        ChangeMessageVisibility,
        Sqs,
        Visibility,
        [CanReceive, CanManage]
    );
    action!(
        ChangeMessageVisibilityBatch,
        Sqs,
        Visibility,
        [CanReceive, CanManage]
    );
    action!(PurgeQueue, Sqs, Destroy, [CanManage]);
    action!(CreateTopic, Sns, Configure, [CanManage]);
    action!(DeleteTopic, Sns, Destroy, [CanManage]);
    action!(
        ListTopics,
        Sns,
        Inspect,
        [CanPublish, CanReceive, CanManage]
    );
    action!(ListSubscriptions, Sns, Inspect, [CanReceive, CanManage]);
    action!(
        ListSubscriptionsByTopic,
        Sns,
        Inspect,
        [CanReceive, CanManage]
    );
    action!(Publish, Sns, Publish, [CanPublish]);
    action!(PublishBatch, Sns, Publish, [CanPublish]);
    action!(Subscribe, Sns, Subscribe, [CanReceive]);
    action!(Unsubscribe, Sns, Destroy, [CanReceive, CanManage]);
    action!(GetTopicAttributes, Sns, Inspect, [CanReceive, CanManage]);
    action!(SetTopicAttributes, Sns, Configure, [CanManage]);
    action!(ConfirmSubscription, Sns, Confirm, []);
    action!(
        GetSubscriptionAttributes,
        Sns,
        Inspect,
        [CanReceive, CanManage]
    );
    action!(
        SetSubscriptionAttributes,
        Sns,
        Configure,
        [CanReceive, CanManage]
    );

    assert_eq!(seen, Action::ALL);
    assert_eq!(seen.len(), 28);
}

#[test]
fn fields_for_every_action() {
    macro_rules! field {
        ($name:ident, $direction:ident, $flag:ident, $field:literal) => {
            assert_eq!(Action::$name.support(Direction::$direction, $field), $flag)
        };
    }
    field!(CreateQueue, Request, P, "Attribute (map)");
    field!(CreateQueue, Request, Y, "QueueName");
    field!(CreateQueue, Request, N, "Tag");
    field!(CreateQueue, Response, Y, "QueueUrl");
    field!(ReceiveMessage, Request, P, "AttributeName.N (array)");
    field!(ReceiveMessage, Request, Y, "MaxNumberOfMessages");
    field!(ReceiveMessage, Request, Y, "MessageAttributeName.N");
    field!(ReceiveMessage, Request, Y, "QueueUrl");
    field!(ReceiveMessage, Request, N, "ReceiveRequestAttemptId");
    field!(ReceiveMessage, Request, N, "VisibilityTimeout");
    field!(ReceiveMessage, Request, Y, "WaitTimeSeconds");
    field!(ReceiveMessage, Response, P, "Message.N.Attribute");
    field!(ReceiveMessage, Response, Y, "Message.N.Body");
    field!(ReceiveMessage, Response, Y, "Message.N.MD5OfBody");
    field!(
        ReceiveMessage,
        Response,
        Y,
        "Message.N.MD5OfMessageAttributes"
    );
    field!(ReceiveMessage, Response, Y, "Message.N.MessageAttribute");
    field!(ReceiveMessage, Response, Y, "Message.N.MessageId");
    field!(ReceiveMessage, Response, Y, "Message.N.ReceiptHandle");
    field!(SendMessage, Request, N, "DelaySeconds");
    field!(SendMessage, Request, Y, "MessageAttribute (map)");
    field!(SendMessage, Request, Y, "MessageBody");
    field!(SendMessage, Request, Y, "MessageDeduplicationId");
    field!(SendMessage, Request, N, "MessageGroupId");
    field!(SendMessage, Request, N, "MessageSystemAttribute");
    field!(SendMessage, Request, Y, "QueueUrl");
    field!(SendMessage, Response, Y, "MD5OfMessageAttributes");
    field!(SendMessage, Response, Y, "MD5OfMessageBody");
    field!(SendMessage, Response, N, "MD5OfMessageSystemAttributes");
    field!(SendMessage, Response, Y, "MessageId");
    field!(SendMessage, Response, Y, "SequenceNumber");
    field!(SendMessageBatch, Request, Y, "QueueUrl");
    field!(
        SendMessageBatch,
        Request,
        P,
        "SendMessageBatchRequestEntry.N (array)"
    );
    field!(
        SendMessageBatch,
        Response,
        Y,
        "BatchResultErrorEntry.N (array)"
    );
    field!(
        SendMessageBatch,
        Response,
        P,
        "SendMessageBatchResultEntry.N (array)"
    );
    field!(ListQueues, Request, N, "MaxResults");
    field!(ListQueues, Request, N, "NextToken");
    field!(ListQueues, Request, Y, "QueueNamePrefix");
    field!(ListQueues, Response, N, "NextToken");
    field!(ListQueues, Response, Y, "QueueUrl.N (array)");
    field!(DeleteMessage, Request, Y, "QueueUrl");
    field!(DeleteMessage, Request, Y, "ReceiptHandle");
    field!(
        DeleteMessageBatch,
        Request,
        Y,
        "DeleteMessageBatchRequestEntry.N (array)"
    );
    field!(DeleteMessageBatch, Request, Y, "QueueUrl");
    field!(
        DeleteMessageBatch,
        Response,
        Y,
        "BatchResultErrorEntry.N (array)"
    );
    field!(
        DeleteMessageBatch,
        Response,
        Y,
        "DeleteMessageBatchResultEntry.N (array)"
    );
    field!(DeleteQueue, Request, Y, "QueueUrl");
    field!(GetQueueUrl, Request, Y, "QueueName");
    field!(GetQueueUrl, Request, Y, "QueueOwnerAWSAccountId");
    field!(GetQueueUrl, Response, Y, "QueueUrl");
    field!(GetQueueAttributes, Request, P, "AttributeName.N (array)");
    field!(GetQueueAttributes, Request, Y, "QueueUrl");
    field!(GetQueueAttributes, Response, P, "Attribute (map)");
    field!(SetQueueAttributes, Request, P, "Attribute (map)");
    field!(SetQueueAttributes, Request, Y, "QueueUrl");
    field!(ChangeMessageVisibility, Request, Y, "QueueUrl");
    field!(ChangeMessageVisibility, Request, Y, "ReceiptHandle");
    field!(ChangeMessageVisibility, Request, P, "VisibilityTimeout");
    field!(ChangeMessageVisibilityBatch, Request, Y, "QueueUrl");
    field!(
        ChangeMessageVisibilityBatch,
        Request,
        P,
        "ChangeMessageVisibilityBatchResultEntry.N (array)"
    );
    field!(PurgeQueue, Request, Y, "QueueUrl");
    field!(CreateTopic, Request, P, "Attributes (map)");
    field!(CreateTopic, Request, Y, "Name");
    field!(CreateTopic, Request, N, "Tags.member.N (array)");
    field!(CreateTopic, Response, Y, "TopicArn");
    field!(DeleteTopic, Request, Y, "TopicArn");
    field!(ListTopics, Request, N, "NextToken");
    field!(ListTopics, Response, N, "NextToken");
    field!(ListTopics, Response, Y, "Topics.member.N (array)");
    field!(ListSubscriptions, Request, N, "NextToken");
    field!(ListSubscriptions, Response, N, "NextToken");
    field!(
        ListSubscriptions,
        Response,
        Y,
        "Subscriptions.member.N (array)"
    );
    field!(ListSubscriptionsByTopic, Request, N, "NextToken");
    field!(ListSubscriptionsByTopic, Request, Y, "TopicArn");
    field!(ListSubscriptionsByTopic, Response, N, "NextToken");
    field!(
        ListSubscriptionsByTopic,
        Response,
        Y,
        "Subscriptions.member.N (array)"
    );
    field!(Publish, Request, Y, "Message");
    field!(Publish, Request, Y, "MessageAttributes");
    field!(Publish, Request, Y, "MessageDeduplicationId");
    field!(Publish, Request, N, "MessageGroupId");
    field!(Publish, Request, N, "MessageStructure");
    field!(Publish, Request, N, "PhoneNumber");
    field!(Publish, Request, Y, "Subject");
    field!(Publish, Request, N, "TargetArn");
    field!(Publish, Request, Y, "TopicArn");
    field!(Publish, Response, Y, "MessageId");
    field!(Publish, Response, N, "SequenceNumber");
    field!(
        PublishBatch,
        Request,
        P,
        "PublishBatchRequestEntries.member.N (array)"
    );
    field!(PublishBatch, Request, Y, "TopicArn");
    field!(PublishBatch, Response, Y, "Failed.member.N (array)");
    field!(PublishBatch, Response, Y, "Successful.member.N (array)");
    field!(Subscribe, Request, P, "Attributes (map)");
    field!(Subscribe, Request, Y, "Endpoint");
    field!(Subscribe, Request, P, "Protocol");
    field!(Subscribe, Request, Y, "ReturnSubscriptionArn");
    field!(Subscribe, Request, Y, "TopicArn");
    field!(Subscribe, Response, Y, "SubscriptionArn");
    field!(Unsubscribe, Request, Y, "SubscriptionArn");
    field!(GetTopicAttributes, Request, Y, "TopicArn");
    field!(GetTopicAttributes, Response, P, "Attributes (map)");
    field!(SetTopicAttributes, Request, P, "AttributeName");
    field!(SetTopicAttributes, Request, Y, "AttributeValue");
    field!(SetTopicAttributes, Request, Y, "TopicArn");
    field!(ConfirmSubscription, Request, N, "AuthenticateOnUnsubscribe");
    field!(ConfirmSubscription, Request, Y, "Token");
    field!(ConfirmSubscription, Request, Y, "TopicArn");
    field!(ConfirmSubscription, Response, Y, "SubscriptionArn");
    field!(GetSubscriptionAttributes, Request, Y, "SubscriptionArn");
    field!(GetSubscriptionAttributes, Response, P, "Attributes (map)");
    field!(SetSubscriptionAttributes, Request, P, "AttributeName");
    field!(SetSubscriptionAttributes, Request, Y, "AttributeValue");
    field!(SetSubscriptionAttributes, Request, Y, "SubscriptionArn");

    assert_eq!(
        Action::Subscribe.support(Direction::Request, "UserData"),
        Unlisted
    );
    assert_eq!(
        Action::ReceiveMessage.support(Direction::Response, "Body"),
        Unlisted
    );
}

#[test]
fn attribute_vocabularies() {
    macro_rules! attr {
        ($kind:ident, $flag:ident, $field:literal) => {
            assert_eq!(Vocabulary::$kind.support($field), $flag)
        };
    }
    attr!(Queue, Y, "All");
    attr!(Queue, Y, "ApproximateNumberOfMessages");
    attr!(Queue, N, "ApproximateNumberOfMessagesDelayed");
    attr!(Queue, Y, "ApproximateNumberOfMessagesNotVisible");
    attr!(Queue, Y, "ContentBasedDeduplication");
    attr!(Queue, Y, "CreatedTimestamp");
    attr!(Queue, N, "DeduplicationScope");
    attr!(Queue, N, "DelaySeconds");
    attr!(Queue, Y, "FifoQueue");
    attr!(Queue, N, "FifoThroughputLimit");
    attr!(Queue, N, "KmsDataKeyReusePeriodSeconds");
    attr!(Queue, N, "KmsMasterKeyId");
    attr!(Queue, N, "LastModifiedTimestamp");
    attr!(Queue, Y, "MaximumMessageSize");
    attr!(Queue, Y, "MessageRetentionPeriod");
    attr!(Queue, N, "Policy");
    attr!(Queue, Y, "QueueArn");
    attr!(Queue, Y, "ReceiveMessageWaitTimeSeconds");
    attr!(Queue, N, "RedriveAllowPolicy");
    attr!(Queue, Y, "RedrivePolicy");
    attr!(Queue, N, "SqsManagedSseEnabled");
    attr!(Queue, Y, "VisibilityTimeout");
    attr!(Message, Y, "All");
    attr!(Message, N, "ApproximateFirstReceiveTimestamp");
    attr!(Message, Y, "ApproximateReceiveCount");
    attr!(Message, N, "AWSTraceHeader");
    attr!(Message, Y, "MessageDeduplicationId");
    attr!(Message, N, "MessageGroupId");
    attr!(Message, Y, "SequenceNumber");
    attr!(Message, Y, "SenderId");
    attr!(Message, Y, "SentTimestamp");
    attr!(Topic, Y, "ContentBasedDeduplication");
    attr!(Topic, N, "DeliveryPolicy");
    attr!(Topic, N, "DisplayName");
    attr!(Topic, N, "EffectiveDeliveryPolicy");
    attr!(Topic, Y, "FifoTopic");
    attr!(Topic, N, "KmsMasterKeyId");
    attr!(Topic, Y, "Owner");
    attr!(Topic, N, "Policy");
    attr!(Topic, N, "SignatureVersion");
    attr!(Topic, Y, "SubscriptionsConfirmed");
    attr!(Topic, Y, "SubscriptionsDeleted");
    attr!(Topic, Y, "SubscriptionsPending");
    attr!(Topic, Y, "TopicArn");
    attr!(Subscription, N, "DeliveryPolicy");
    attr!(Subscription, N, "FilterPolicy");
    attr!(Subscription, N, "RawMessageDelivery");
    attr!(Subscription, N, "RedrivePolicy");
    attr!(Subscription, N, "SubscriptionRoleArn");

    assert_eq!(Vocabulary::Subscription.support("Custom"), Unlisted);
}
