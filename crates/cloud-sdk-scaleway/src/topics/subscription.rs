use super::{
    Endpoint, ObservedEndpoint, SubscriptionArn, SubscriptionIdentity, TopicArn,
    attributes::ATTRIBUTES,
};
use crate::messaging::{
    Error, Fields, Node, Protected, Scope, child, leaf, operation, push, required,
};
use crate::wire::xml::{Field, Occurs};
use alloc::vec::Vec;

/// Subscribe a specific endpoint. No subscription attributes are writable.
pub struct Subscribe<'a> {
    /// Topic being subscribed to.
    pub topic: &'a TopicArn,
    /// Explicit protocol and its corresponding endpoint.
    pub endpoint: Endpoint<'a>,
    /// Request a real ARN even before confirmation.
    pub return_subscription_arn: Option<bool>,
}

impl Subscribe<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.topic.add(fields)?;
        self.endpoint.add(fields)?;
        if let Some(flag) = self.return_subscription_arn {
            fields.flag("ReturnSubscriptionArn", flag)?;
        }
        Ok(())
    }

    fn parse(&self, _: Scope, node: Node<'_, '_>) -> Result<SubscriptionIdentity, Error> {
        let identity = SubscriptionIdentity::read(self.topic, node, false)?;
        if identity == SubscriptionIdentity::Pending
            && (self.return_subscription_arn == Some(true)
                || !matches!(self.endpoint, Endpoint::Http(_)))
        {
            return Err(Error::Mismatch);
        }
        Ok(identity)
    }
}
const ARN: &[Field<'static>] = &[Field::text("SubscriptionArn")];
operation!(Subscribe<'_>, Subscribe, SubscriptionIdentity, ARN);

/// Redeem a token from a separately authenticated confirmation message.
/// Never supply an entire URL; the SDK neither fetches nor follows one.
pub struct ConfirmSubscription<'a> {
    /// Expected topic.
    pub topic: &'a TopicArn,
    /// Sensitive, opaque token.
    pub token: &'a str,
}

impl ConfirmSubscription<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.topic.add(fields)?;
        if self.token.len() > 4096 {
            return Err(Error::Limit);
        }
        if self.token.is_empty()
            || self.token.contains("://")
            || !self.token.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(Error::Invalid);
        }
        fields.add("Token", self.token)
    }

    fn parse(&self, _: Scope, node: Node<'_, '_>) -> Result<SubscriptionArn, Error> {
        leaf(child(node, "SubscriptionArn")?, 512, |s| {
            SubscriptionArn::bound(self.topic, s)
        })
    }
}
operation!(
    ConfirmSubscription<'_>,
    ConfirmSubscription,
    SubscriptionArn,
    ARN
);

/// Stop delivery for a concrete subscription.
pub struct Unsubscribe<'a> {
    /// No pending/deleted markers are accepted here.
    pub subscription: &'a SubscriptionArn,
}

impl Unsubscribe<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.subscription.add(fields)
    }
}
operation!(Unsubscribe<'_>, Unsubscribe);

/// A checked listing member. Endpoints are observations, not authorizations.
#[derive(Debug)]
pub struct Subscription {
    /// Concrete or transitional identity.
    pub identity: SubscriptionIdentity,
    /// Account identifier, matched to the project.
    pub owner: Protected,
    /// Scoped topic.
    pub topic: TopicArn,
    /// Endpoint validated together with its protocol.
    pub endpoint: ObservedEndpoint,
}

const LIST: &[Field<'static>] = &[Field::record(
    "Subscriptions",
    &[Field::record(
        "member",
        &[
            Field::text("SubscriptionArn"),
            Field::text("Owner"),
            Field::text("Protocol"),
            Field::text("Endpoint"),
            Field::text("TopicArn"),
        ],
    )
    .occurs(Occurs::Repeated)],
)];

fn subscriptions(
    scope: Scope,
    node: Node<'_, '_>,
    filter: Option<&TopicArn>,
) -> Result<Vec<Subscription>, Error> {
    let mut entries: Vec<Subscription> = Vec::new();
    for member in child(node, "Subscriptions")?.children() {
        let topic = TopicArn::read(scope, member)?;
        if filter.is_some_and(|t| t != &topic) {
            return Err(Error::Mismatch);
        }
        let owner = required(member, "Owner", 44)?;
        if !scope.owns(owner.raw()) {
            return Err(Error::Scope);
        }
        let identity = SubscriptionIdentity::read(&topic, member, true)?;
        if matches!(identity, SubscriptionIdentity::Assigned(_))
            && entries.iter().any(|entry| entry.identity == identity)
        {
            return Err(Error::Duplicate);
        }
        let endpoint = ObservedEndpoint::read(scope, member)?;
        if identity == SubscriptionIdentity::Pending
            && !matches!(endpoint, ObservedEndpoint::Http(_))
        {
            return Err(Error::Mismatch);
        }
        push(
            &mut entries,
            Subscription {
                identity,
                owner,
                topic,
                endpoint,
            },
            1000,
        )?;
    }
    Ok(entries)
}

/// List subscriptions in the bound account. Pagination is not admitted.
pub struct ListSubscriptions;

impl ListSubscriptions {
    fn fields(&self, _: &mut Fields<'_>) -> Result<(), Error> {
        Ok(())
    }

    fn parse(&self, scope: Scope, node: Node<'_, '_>) -> Result<Vec<Subscription>, Error> {
        subscriptions(scope, node, None)
    }
}
operation!(
    ListSubscriptions,
    ListSubscriptions,
    Vec<Subscription>,
    LIST
);

/// List only subscriptions belonging to one exact topic.
pub struct ListSubscriptionsByTopic<'a> {
    /// Topic to match in every returned member.
    pub topic: &'a TopicArn,
}

impl ListSubscriptionsByTopic<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.topic.add(fields)
    }

    fn parse(&self, scope: Scope, node: Node<'_, '_>) -> Result<Vec<Subscription>, Error> {
        subscriptions(scope, node, Some(self.topic))
    }
}
operation!(
    ListSubscriptionsByTopic<'_>,
    ListSubscriptionsByTopic,
    Vec<Subscription>,
    LIST
);

/// The entire admitted subscription attribute map is currently empty.
#[derive(Debug, Eq, PartialEq)]
pub struct SubscriptionAttributes;

/// Check the subscription attribute envelope. No map entry is currently admitted.
pub struct GetSubscriptionAttributes<'a> {
    /// Concrete subscription.
    pub subscription: &'a SubscriptionArn,
}

impl GetSubscriptionAttributes<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.subscription.add(fields)
    }

    fn parse(&self, _: Scope, node: Node<'_, '_>) -> Result<SubscriptionAttributes, Error> {
        if child(node, "Attributes")?.children().next().is_some() {
            return Err(Error::Unsupported);
        }
        Ok(SubscriptionAttributes)
    }
}
operation!(
    GetSubscriptionAttributes<'_>,
    GetSubscriptionAttributes,
    SubscriptionAttributes,
    ATTRIBUTES
);

/// All five C2 subscription attribute names are explicitly marked unsupported.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SubscriptionAttribute {
    /// Unsupported delivery policy.
    DeliveryPolicy,
    /// Unsupported filter policy.
    FilterPolicy,
    /// Unsupported raw delivery.
    RawMessageDelivery,
    /// Unsupported redrive policy.
    RedrivePolicy,
    /// Unsupported role identifier.
    SubscriptionRoleArn,
}

/// Capability check for a listed action with no admissible attribute name.
/// Preparation returns Unsupported before accepting values or encoding bytes.
pub struct SetSubscriptionAttributes<'a> {
    /// Concrete subscription.
    pub subscription: &'a SubscriptionArn,
    /// Requested capability (all currently denied).
    pub attribute: SubscriptionAttribute,
}

impl SetSubscriptionAttributes<'_> {
    fn fields(&self, _: &mut Fields<'_>) -> Result<(), Error> {
        Err(Error::Unsupported)
    }
}
operation!(SetSubscriptionAttributes<'_>, SetSubscriptionAttributes);
