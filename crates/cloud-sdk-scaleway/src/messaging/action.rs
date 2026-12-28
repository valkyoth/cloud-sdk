use crate::wire::aws_query::Service;
use cloud_sdk::transport::DeliveryPhase;

/// Product credential permissions, not locally proven IAM grants.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Permission {
    /// Manage product resources.
    CanManage,
    /// Send or publish messages.
    CanPublish,
    /// Receive, acknowledge or subscribe.
    CanReceive,
}

pub use crate::identity::MessagingPermissions as Permissions;

impl Permissions {
    /// Match any listed alternative. An empty permission list on confirmation
    /// still requires the correct project, region and credential family.
    #[must_use]
    pub fn permits(self, action: Action) -> bool {
        let required = action.permissions();
        action.has_supported_input()
            && (required.is_empty()
                || required.iter().any(|permission| match permission {
                    Permission::CanManage => self.can_manage,
                    Permission::CanPublish => self.can_publish,
                    Permission::CanReceive => self.can_receive,
                }))
    }
}

/// Local intent classification. A dequeue is not an ordinary read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Effect {
    /// Observe metadata.
    Inspect,
    /// Create a resource or change configuration.
    Configure,
    /// Publish or enqueue payloads.
    Publish,
    /// Receive messages and change their visibility.
    Receive,
    /// Delete one or more delivered messages.
    Acknowledge,
    /// Change the visibility of one or more receipts.
    Visibility,
    /// Configure delivery to an explicitly chosen endpoint.
    Subscribe,
    /// Redeem a caller-supplied confirmation token.
    Confirm,
    /// Delete a resource, terminate a subscription, or purge messages.
    Destroy,
}

macro_rules! actions {
    ($($name:ident => $service:ident, $effect:ident, [$($permission:ident),*];)*) => {
        /// Every action in the C2 messaging support tables, including actions
        /// with no currently admitted parameter combination.
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        #[non_exhaustive]
        pub enum Action {
            $(
                #[doc = concat!("AWS Query action: ", stringify!($name), ".")]
                $name,
            )*
        }

        impl Action {
            /// Complete C2 action matrix, not an authorization list.
            pub const ALL: &'static [Self] = &[$(Self::$name,)*];

            /// Exact AWS Query Action value.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self { $(Self::$name => stringify!($name),)* }
            }

            /// Service bound to this action.
            #[must_use]
            pub const fn service(self) -> Service {
                match self { $(Self::$name => Service::$service,)* }
            }

            /// The caller effect that must be expressly accepted.
            #[must_use]
            pub const fn effect(self) -> Effect {
                match self { $(Self::$name => Effect::$effect,)* }
            }

            /// Any one listed permission suffices per C2. An empty list means
            /// the table says None; it does not select authentication behavior.
            #[must_use]
            pub const fn permissions(self) -> &'static [Permission] {
                match self { $(Self::$name => &[$(Permission::$permission,)*],)* }
            }

            pub(crate) const fn envelope(self) -> (&'static str, &'static str) {
                match self { $(Self::$name => (concat!(stringify!($name), "Response"),
                    concat!(stringify!($name), "Result")),)* }
            }
        }
    };
}

actions! {
    CreateQueue => Sqs, Configure, [CanManage];
    ReceiveMessage => Sqs, Receive, [CanReceive];
    SendMessage => Sqs, Publish, [CanPublish];
    SendMessageBatch => Sqs, Publish, [CanPublish];
    ListQueues => Sqs, Inspect, [CanManage];
    DeleteMessage => Sqs, Acknowledge, [CanReceive];
    DeleteMessageBatch => Sqs, Acknowledge, [CanReceive];
    DeleteQueue => Sqs, Destroy, [CanManage];
    GetQueueUrl => Sqs, Inspect, [CanPublish, CanReceive, CanManage];
    GetQueueAttributes => Sqs, Inspect, [CanPublish, CanReceive, CanManage];
    SetQueueAttributes => Sqs, Configure, [CanManage];
    ChangeMessageVisibility => Sqs, Visibility, [CanReceive, CanManage];
    ChangeMessageVisibilityBatch => Sqs, Visibility, [CanReceive, CanManage];
    PurgeQueue => Sqs, Destroy, [CanManage];
    CreateTopic => Sns, Configure, [CanManage];
    DeleteTopic => Sns, Destroy, [CanManage];
    ListTopics => Sns, Inspect, [CanPublish, CanReceive, CanManage];
    ListSubscriptions => Sns, Inspect, [CanReceive, CanManage];
    ListSubscriptionsByTopic => Sns, Inspect, [CanReceive, CanManage];
    Publish => Sns, Publish, [CanPublish];
    PublishBatch => Sns, Publish, [CanPublish];
    Subscribe => Sns, Subscribe, [CanReceive];
    Unsubscribe => Sns, Destroy, [CanReceive, CanManage];
    GetTopicAttributes => Sns, Inspect, [CanReceive, CanManage];
    SetTopicAttributes => Sns, Configure, [CanManage];
    ConfirmSubscription => Sns, Confirm, [];
    GetSubscriptionAttributes => Sns, Inspect, [CanReceive, CanManage];
    SetSubscriptionAttributes => Sns, Configure, [CanReceive, CanManage];
}

impl Action {
    /// Whether an ambiguous failed attempt requires reconciliation before
    /// considering another attempt. There is no implicit retry in this layer.
    #[must_use]
    pub const fn requires_reconciliation(self, phase: DeliveryPhase) -> bool {
        !matches!(self.effect(), Effect::Inspect) && !matches!(phase, DeliveryPhase::NotSent)
    }

    /// The table lists SetSubscriptionAttributes, but no writable attributes.
    #[must_use]
    pub const fn has_supported_input(self) -> bool {
        !matches!(self, Self::SetSubscriptionAttributes)
    }
}
