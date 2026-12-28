use super::Action;

/// Direction of a parameter in the Scaleway support matrix.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Direction {
    /// Input parameter.
    Request,
    /// Response member.
    Response,
}

/// Published status of a C2 row. This is diagnostic metadata only.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Support {
    /// Supported, subject to the operation contract.
    Yes,
    /// Only the documented subset is supported.
    Partial,
    /// Explicitly unsupported.
    No,
    /// Not present in the pinned support table.
    Unlisted,
}

/// C2 attribute vocabularies, independent of mutability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Vocabulary {
    /// Queue metadata.
    Queue,
    /// Message system metadata.
    Message,
    /// Topic metadata.
    Topic,
    /// Subscription settings.
    Subscription,
}

impl Action {
    /// Look up the exact C2 row spelling, including array and map annotations.
    /// This does not accept or encode a parameter.
    #[must_use]
    pub fn support(self, direction: Direction, field: &str) -> Support {
        match (self, direction, field) {
            (Self::CreateQueue, Direction::Request, "Attribute (map)") => Support::Partial,
            (Self::CreateQueue, Direction::Request, "QueueName") => Support::Yes,
            (Self::CreateQueue, Direction::Request, "Tag") => Support::No,
            (Self::CreateQueue, Direction::Response, "QueueUrl") => Support::Yes,
            (Self::ReceiveMessage, Direction::Request, "AttributeName.N (array)") => {
                Support::Partial
            }
            (Self::ReceiveMessage, Direction::Request, "MaxNumberOfMessages") => Support::Yes,
            (Self::ReceiveMessage, Direction::Request, "MessageAttributeName.N") => Support::Yes,
            (Self::ReceiveMessage, Direction::Request, "QueueUrl") => Support::Yes,
            (Self::ReceiveMessage, Direction::Request, "ReceiveRequestAttemptId") => Support::No,
            (Self::ReceiveMessage, Direction::Request, "VisibilityTimeout") => Support::No,
            (Self::ReceiveMessage, Direction::Request, "WaitTimeSeconds") => Support::Yes,
            (Self::ReceiveMessage, Direction::Response, "Message.N.Attribute") => Support::Partial,
            (Self::ReceiveMessage, Direction::Response, "Message.N.Body") => Support::Yes,
            (Self::ReceiveMessage, Direction::Response, "Message.N.MD5OfBody") => Support::Yes,
            (Self::ReceiveMessage, Direction::Response, "Message.N.MD5OfMessageAttributes") => {
                Support::Yes
            }
            (Self::ReceiveMessage, Direction::Response, "Message.N.MessageAttribute") => {
                Support::Yes
            }
            (Self::ReceiveMessage, Direction::Response, "Message.N.MessageId") => Support::Yes,
            (Self::ReceiveMessage, Direction::Response, "Message.N.ReceiptHandle") => Support::Yes,
            (Self::SendMessage, Direction::Request, "DelaySeconds") => Support::No,
            (Self::SendMessage, Direction::Request, "MessageAttribute (map)") => Support::Yes,
            (Self::SendMessage, Direction::Request, "MessageBody") => Support::Yes,
            (Self::SendMessage, Direction::Request, "MessageDeduplicationId") => Support::Yes,
            (Self::SendMessage, Direction::Request, "MessageGroupId") => Support::No,
            (Self::SendMessage, Direction::Request, "MessageSystemAttribute") => Support::No,
            (Self::SendMessage, Direction::Request, "QueueUrl") => Support::Yes,
            (Self::SendMessage, Direction::Response, "MD5OfMessageAttributes") => Support::Yes,
            (Self::SendMessage, Direction::Response, "MD5OfMessageBody") => Support::Yes,
            (Self::SendMessage, Direction::Response, "MD5OfMessageSystemAttributes") => Support::No,
            (Self::SendMessage, Direction::Response, "MessageId") => Support::Yes,
            (Self::SendMessage, Direction::Response, "SequenceNumber") => Support::Yes,
            (Self::SendMessageBatch, Direction::Request, "QueueUrl") => Support::Yes,
            (
                Self::SendMessageBatch,
                Direction::Request,
                "SendMessageBatchRequestEntry.N (array)",
            ) => Support::Partial,
            (Self::SendMessageBatch, Direction::Response, "BatchResultErrorEntry.N (array)") => {
                Support::Yes
            }
            (
                Self::SendMessageBatch,
                Direction::Response,
                "SendMessageBatchResultEntry.N (array)",
            ) => Support::Partial,
            (Self::ListQueues, Direction::Request, "MaxResults") => Support::No,
            (Self::ListQueues, Direction::Request, "NextToken") => Support::No,
            (Self::ListQueues, Direction::Request, "QueueNamePrefix") => Support::Yes,
            (Self::ListQueues, Direction::Response, "NextToken") => Support::No,
            (Self::ListQueues, Direction::Response, "QueueUrl.N (array)") => Support::Yes,
            (Self::DeleteMessage, Direction::Request, "QueueUrl") => Support::Yes,
            (Self::DeleteMessage, Direction::Request, "ReceiptHandle") => Support::Yes,
            (
                Self::DeleteMessageBatch,
                Direction::Request,
                "DeleteMessageBatchRequestEntry.N (array)",
            ) => Support::Yes,
            (Self::DeleteMessageBatch, Direction::Request, "QueueUrl") => Support::Yes,
            (Self::DeleteMessageBatch, Direction::Response, "BatchResultErrorEntry.N (array)") => {
                Support::Yes
            }
            (
                Self::DeleteMessageBatch,
                Direction::Response,
                "DeleteMessageBatchResultEntry.N (array)",
            ) => Support::Yes,
            (Self::DeleteQueue, Direction::Request, "QueueUrl") => Support::Yes,
            (Self::GetQueueUrl, Direction::Request, "QueueName") => Support::Yes,
            (Self::GetQueueUrl, Direction::Request, "QueueOwnerAWSAccountId") => Support::Yes,
            (Self::GetQueueUrl, Direction::Response, "QueueUrl") => Support::Yes,
            (Self::GetQueueAttributes, Direction::Request, "AttributeName.N (array)") => {
                Support::Partial
            }
            (Self::GetQueueAttributes, Direction::Request, "QueueUrl") => Support::Yes,
            (Self::GetQueueAttributes, Direction::Response, "Attribute (map)") => Support::Partial,
            (Self::SetQueueAttributes, Direction::Request, "Attribute (map)") => Support::Partial,
            (Self::SetQueueAttributes, Direction::Request, "QueueUrl") => Support::Yes,
            (Self::ChangeMessageVisibility, Direction::Request, "QueueUrl") => Support::Yes,
            (Self::ChangeMessageVisibility, Direction::Request, "ReceiptHandle") => Support::Yes,
            (Self::ChangeMessageVisibility, Direction::Request, "VisibilityTimeout") => {
                Support::Partial
            }
            (Self::ChangeMessageVisibilityBatch, Direction::Request, "QueueUrl") => Support::Yes,
            (
                Self::ChangeMessageVisibilityBatch,
                Direction::Request,
                "ChangeMessageVisibilityBatchResultEntry.N (array)",
            ) => Support::Partial,
            (Self::PurgeQueue, Direction::Request, "QueueUrl") => Support::Yes,
            (Self::CreateTopic, Direction::Request, "Attributes (map)") => Support::Partial,
            (Self::CreateTopic, Direction::Request, "Name") => Support::Yes,
            (Self::CreateTopic, Direction::Request, "Tags.member.N (array)") => Support::No,
            (Self::CreateTopic, Direction::Response, "TopicArn") => Support::Yes,
            (Self::DeleteTopic, Direction::Request, "TopicArn") => Support::Yes,
            (Self::ListTopics, Direction::Request, "NextToken") => Support::No,
            (Self::ListTopics, Direction::Response, "NextToken") => Support::No,
            (Self::ListTopics, Direction::Response, "Topics.member.N (array)") => Support::Yes,
            (Self::ListSubscriptions, Direction::Request, "NextToken") => Support::No,
            (Self::ListSubscriptions, Direction::Response, "NextToken") => Support::No,
            (Self::ListSubscriptions, Direction::Response, "Subscriptions.member.N (array)") => {
                Support::Yes
            }
            (Self::ListSubscriptionsByTopic, Direction::Request, "NextToken") => Support::No,
            (Self::ListSubscriptionsByTopic, Direction::Request, "TopicArn") => Support::Yes,
            (Self::ListSubscriptionsByTopic, Direction::Response, "NextToken") => Support::No,
            (
                Self::ListSubscriptionsByTopic,
                Direction::Response,
                "Subscriptions.member.N (array)",
            ) => Support::Yes,
            (Self::Publish, Direction::Request, "Message") => Support::Yes,
            (Self::Publish, Direction::Request, "MessageAttributes") => Support::Yes,
            (Self::Publish, Direction::Request, "MessageDeduplicationId") => Support::Yes,
            (Self::Publish, Direction::Request, "MessageGroupId") => Support::No,
            (Self::Publish, Direction::Request, "MessageStructure") => Support::No,
            (Self::Publish, Direction::Request, "PhoneNumber") => Support::No,
            (Self::Publish, Direction::Request, "Subject") => Support::Yes,
            (Self::Publish, Direction::Request, "TargetArn") => Support::No,
            (Self::Publish, Direction::Request, "TopicArn") => Support::Yes,
            (Self::Publish, Direction::Response, "MessageId") => Support::Yes,
            (Self::Publish, Direction::Response, "SequenceNumber") => Support::No,
            (
                Self::PublishBatch,
                Direction::Request,
                "PublishBatchRequestEntries.member.N (array)",
            ) => Support::Partial,
            (Self::PublishBatch, Direction::Request, "TopicArn") => Support::Yes,
            (Self::PublishBatch, Direction::Response, "Failed.member.N (array)") => Support::Yes,
            (Self::PublishBatch, Direction::Response, "Successful.member.N (array)") => {
                Support::Yes
            }
            (Self::Subscribe, Direction::Request, "Attributes (map)") => Support::Partial,
            (Self::Subscribe, Direction::Request, "Endpoint") => Support::Yes,
            (Self::Subscribe, Direction::Request, "Protocol") => Support::Partial,
            (Self::Subscribe, Direction::Request, "ReturnSubscriptionArn") => Support::Yes,
            (Self::Subscribe, Direction::Request, "TopicArn") => Support::Yes,
            (Self::Subscribe, Direction::Response, "SubscriptionArn") => Support::Yes,
            (Self::Unsubscribe, Direction::Request, "SubscriptionArn") => Support::Yes,
            (Self::GetTopicAttributes, Direction::Request, "TopicArn") => Support::Yes,
            (Self::GetTopicAttributes, Direction::Response, "Attributes (map)") => Support::Partial,
            (Self::SetTopicAttributes, Direction::Request, "AttributeName") => Support::Partial,
            (Self::SetTopicAttributes, Direction::Request, "AttributeValue") => Support::Yes,
            (Self::SetTopicAttributes, Direction::Request, "TopicArn") => Support::Yes,
            (Self::ConfirmSubscription, Direction::Request, "AuthenticateOnUnsubscribe") => {
                Support::No
            }
            (Self::ConfirmSubscription, Direction::Request, "Token") => Support::Yes,
            (Self::ConfirmSubscription, Direction::Request, "TopicArn") => Support::Yes,
            (Self::ConfirmSubscription, Direction::Response, "SubscriptionArn") => Support::Yes,
            (Self::GetSubscriptionAttributes, Direction::Request, "SubscriptionArn") => {
                Support::Yes
            }
            (Self::GetSubscriptionAttributes, Direction::Response, "Attributes (map)") => {
                Support::Partial
            }
            (Self::SetSubscriptionAttributes, Direction::Request, "AttributeName") => {
                Support::Partial
            }
            (Self::SetSubscriptionAttributes, Direction::Request, "AttributeValue") => Support::Yes,
            (Self::SetSubscriptionAttributes, Direction::Request, "SubscriptionArn") => {
                Support::Yes
            }
            _ => Support::Unlisted,
        }
    }
}

impl Vocabulary {
    /// Look up a published attribute spelling. Only typed action data can
    /// be serialized, regardless of this result.
    #[must_use]
    pub fn support(self, name: &str) -> Support {
        match (self, name) {
            (Self::Queue, "All") => Support::Yes,
            (Self::Queue, "ApproximateNumberOfMessages") => Support::Yes,
            (Self::Queue, "ApproximateNumberOfMessagesDelayed") => Support::No,
            (Self::Queue, "ApproximateNumberOfMessagesNotVisible") => Support::Yes,
            (Self::Queue, "ContentBasedDeduplication") => Support::Yes,
            (Self::Queue, "CreatedTimestamp") => Support::Yes,
            (Self::Queue, "DeduplicationScope") => Support::No,
            (Self::Queue, "DelaySeconds") => Support::No,
            (Self::Queue, "FifoQueue") => Support::Yes,
            (Self::Queue, "FifoThroughputLimit") => Support::No,
            (Self::Queue, "KmsDataKeyReusePeriodSeconds") => Support::No,
            (Self::Queue, "KmsMasterKeyId") => Support::No,
            (Self::Queue, "LastModifiedTimestamp") => Support::No,
            (Self::Queue, "MaximumMessageSize") => Support::Yes,
            (Self::Queue, "MessageRetentionPeriod") => Support::Yes,
            (Self::Queue, "Policy") => Support::No,
            (Self::Queue, "QueueArn") => Support::Yes,
            (Self::Queue, "ReceiveMessageWaitTimeSeconds") => Support::Yes,
            (Self::Queue, "RedriveAllowPolicy") => Support::No,
            (Self::Queue, "RedrivePolicy") => Support::Yes,
            (Self::Queue, "SqsManagedSseEnabled") => Support::No,
            (Self::Queue, "VisibilityTimeout") => Support::Yes,
            (Self::Message, "All") => Support::Yes,
            (Self::Message, "ApproximateFirstReceiveTimestamp") => Support::No,
            (Self::Message, "ApproximateReceiveCount") => Support::Yes,
            (Self::Message, "AWSTraceHeader") => Support::No,
            (Self::Message, "MessageDeduplicationId") => Support::Yes,
            (Self::Message, "MessageGroupId") => Support::No,
            (Self::Message, "SequenceNumber") => Support::Yes,
            (Self::Message, "SenderId") => Support::Yes,
            (Self::Message, "SentTimestamp") => Support::Yes,
            (Self::Topic, "ContentBasedDeduplication") => Support::Yes,
            (Self::Topic, "DeliveryPolicy") => Support::No,
            (Self::Topic, "DisplayName") => Support::No,
            (Self::Topic, "EffectiveDeliveryPolicy") => Support::No,
            (Self::Topic, "FifoTopic") => Support::Yes,
            (Self::Topic, "KmsMasterKeyId") => Support::No,
            (Self::Topic, "Owner") => Support::Yes,
            (Self::Topic, "Policy") => Support::No,
            (Self::Topic, "SignatureVersion") => Support::No,
            (Self::Topic, "SubscriptionsConfirmed") => Support::Yes,
            (Self::Topic, "SubscriptionsDeleted") => Support::Yes,
            (Self::Topic, "SubscriptionsPending") => Support::Yes,
            (Self::Topic, "TopicArn") => Support::Yes,
            (Self::Subscription, "DeliveryPolicy") => Support::No,
            (Self::Subscription, "FilterPolicy") => Support::No,
            (Self::Subscription, "RawMessageDelivery") => Support::No,
            (Self::Subscription, "RedrivePolicy") => Support::No,
            (Self::Subscription, "SubscriptionRoleArn") => Support::No,
            _ => Support::Unlisted,
        }
    }
}
