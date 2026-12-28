//! Scaleway Topics and Events: SNS-compatible typed AWS Query operations.
//!
//! The fixed service origin is independent of every endpoint, ARN and token
//! carried in the signed body. No callback or confirmation URL is followed.
//!
//! ```
//! use cloud_sdk_scaleway::{
//!     messaging::{Action, Effect, Error, Intent, Message, Operation, Permissions, Region, Scope},
//!     topics::{Publication, Publish, Published, TopicArn},
//!     wire::aws_query::Service,
//! };
//! # fn main() -> Result<(), Error> {
//! let scope = Scope::new(Region::NlAms, "11111111-2222-4333-8444-555555555555")?;
//! let topic = TopicArn::parse(scope,
//!     "arn:scw:sns:nl-ams:project-11111111-2222-4333-8444-555555555555:news")?;
//! let intent = Intent::new(scope, Action::Publish, Effect::Publish)?;
//! let publication = Publication { message: Message::standard("notice"), subject: None };
//! let mut bytes = [0; 512];
//! let query = Publish { topic: &topic, publication }.prepare(intent, &mut bytes)?;
//! // In production obtain all three arguments from the credential binding.
//! let granted = Permissions { can_publish: true, ..Permissions::default() };
//! query.check_credential(scope, Service::Sns, granted)?;
//! assert_eq!(query.authority(), "sns.mnq.nl-ams.scaleway.com");
//! let reply = br#"<PublishResponse xmlns="http://sns.amazonaws.com/doc/2010-03-31/">
//!   <PublishResult><MessageId>accepted</MessageId></PublishResult>
//!   <ResponseMetadata><RequestId>fixture</RequestId></ResponseMetadata>
//! </PublishResponse>"#;
//! let result: Published = query.decode(200, "text/xml", reply)?.value;
//! assert!(result.message_id.with_text(|id| id == "accepted"));
//! # Ok(()) }
//! ```

mod attributes;
mod endpoint;
mod identity;
mod publish;
mod subscription;
mod topic;

pub use attributes::{GetTopicAttributes, SetTopicAttributes, TopicAttributes};
pub use endpoint::{Endpoint, FunctionEndpoint, ObservedEndpoint};
pub use identity::{SubscriptionArn, SubscriptionIdentity, TopicArn};
pub use publish::{Publication, Publish, PublishBatch, Published, PublishedEntry};
pub use subscription::{
    ConfirmSubscription, GetSubscriptionAttributes, ListSubscriptions, ListSubscriptionsByTopic,
    SetSubscriptionAttributes, Subscribe, Subscription, SubscriptionAttribute,
    SubscriptionAttributes, Unsubscribe,
};
pub use topic::{CreateTopic, DeleteTopic, ListTopics, TopicSettings};
