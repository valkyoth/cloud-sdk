//! Scaleway Queues: typed SQS-compatible AWS Query operations.
//!
//! Use [crate::messaging::Operation] to prepare a request and consume the
//! prepared value to decode the matching checked XML response. Queue URLs
//! are data only. They never influence the HTTPS origin or request target.
//!
//! ```
//! use cloud_sdk_scaleway::{
//!     messaging::{Action, Effect, Error, Intent, Operation, Permissions, Region, Scope},
//!     queues::{GetQueueUrl, QueueUrl},
//!     wire::aws_query::Service,
//! };
//! # fn main() -> Result<(), Error> {
//! let scope = Scope::new(Region::FrPar, "11111111-2222-4333-8444-555555555555")?;
//! let intent = Intent::new(scope, Action::GetQueueUrl, Effect::Inspect)?;
//! let mut bytes = [0; 512];
//! let query = GetQueueUrl { name: "work", owner: None }.prepare(intent, &mut bytes)?;
//! // In production obtain all three arguments from the credential binding.
//! let granted = Permissions { can_receive: true, ..Permissions::default() };
//! query.check_credential(scope, Service::Sqs, granted)?;
//! assert_eq!(query.target(), "/");
//! // Substitute an offline fixture for the adapter's complete response.
//! let reply = br#"<GetQueueUrlResponse xmlns="http://queue.amazonaws.com/doc/2012-11-05/">
//!   <GetQueueUrlResult>
//!     <QueueUrl>https://sqs.mnq.fr-par.scaleway.com/project-11111111-2222-4333-8444-555555555555/work</QueueUrl>
//!   </GetQueueUrlResult>
//!   <ResponseMetadata><RequestId>fixture</RequestId></ResponseMetadata>
//! </GetQueueUrlResponse>"#;
//! let queue: QueueUrl = query.decode(200, "text/xml", reply)?.value;
//! assert_eq!(queue.name(), "work");
//! # Ok(()) }
//! ```

mod attributes;
mod delivery;
mod identity;
mod receive;
mod received_attribute;
mod redrive;
mod send;

pub use attributes::{
    AttributeName, GetQueueAttributes, QueueAttributes, QueueSettings, QueueVisibility,
    SetQueueAttributes,
};
pub use delivery::{
    ChangeMessageVisibility, ChangeMessageVisibilityBatch, DeleteMessage, DeleteMessageBatch,
    Visibility, VisibilityChange,
};
pub use identity::{CreateQueue, DeleteQueue, GetQueueUrl, ListQueues, PurgeQueue, QueueUrl};
pub use receive::{
    Delivery, MessageField, Receipt, ReceiveMessage, Received, ReceivedAttribute, ReceivedValue,
    SystemAttributes,
};
pub use redrive::{Redrive, RedrivePolicy};
pub use send::{Digest, SendMessage, SendMessageBatch, Sent};
