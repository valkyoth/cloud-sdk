use crate::{
    identity::{MessagingArn, MessagingResource},
    messaging::{Error, Fields, Node, Scope, child, copy, leaf},
    wire::aws_query::Service,
};
use alloc::string::String;
use core::fmt;

/// One exact `arn:scw:sns:region:project-uuid:topic`.
#[derive(Eq, PartialEq)]
pub struct TopicArn {
    scope: Scope,
    value: String,
}

impl TopicArn {
    /// Require the Scaleway partition, SNS service, bound project and region,
    /// and a canonical topic name with no subscription component.
    pub fn parse(scope: Scope, arn: &str) -> Result<Self, Error> {
        let parsed = MessagingArn::parse(arn).map_err(|_| Error::Scope)?;
        scope
            .destination(Service::Sns)?
            .verify_messaging_scope(parsed)
            .map_err(|_| Error::Scope)?;
        if !matches!(parsed.resource(), MessagingResource::Topic(_)) {
            return Err(Error::Scope);
        }
        Ok(Self {
            scope,
            value: copy(arn)?,
        })
    }

    /// The validated project and region.
    #[must_use]
    pub const fn scope(&self) -> Scope {
        self.scope
    }

    /// Exact AWS-compatible identity.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.value
    }

    /// Exact, case-sensitive topic name.
    #[must_use]
    pub fn name(&self) -> &str {
        self.value.rsplit(':').next().unwrap_or_default()
    }

    /// Whether this topic has a FIFO name.
    #[must_use]
    pub fn fifo(&self) -> bool {
        self.name().ends_with(".fifo")
    }

    pub(super) fn add<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        fields.scope.check(self.scope)?;
        fields.add("TopicArn", self.as_str())
    }

    pub(super) fn read(scope: Scope, node: Node<'_, '_>) -> Result<Self, Error> {
        leaf(child(node, "TopicArn")?, 512, |text| {
            Self::parse(scope, text)
        })
    }
}

impl fmt::Debug for TopicArn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TopicArn([redacted])")
    }
}

/// A resource ARN, never a placeholder for a pending confirmation.
#[derive(Eq, PartialEq)]
pub struct SubscriptionArn {
    topic: TopicArn,
    value: String,
}

impl SubscriptionArn {
    /// Check the entire topic ARN and final subscription UUID.
    pub fn parse(scope: Scope, input: &str) -> Result<Self, Error> {
        if input.len() > 512 {
            return Err(Error::Limit);
        }
        let parsed = MessagingArn::parse(input).map_err(|_| Error::Scope)?;
        scope
            .destination(Service::Sns)?
            .verify_messaging_scope(parsed)
            .map_err(|_| Error::Scope)?;
        let (prefix, _) = input.rsplit_once(':').ok_or(Error::Scope)?;
        if !matches!(parsed.resource(), MessagingResource::Subscription { .. }) {
            return Err(Error::Scope);
        }
        Ok(Self {
            topic: TopicArn::parse(scope, prefix)?,
            value: copy(input)?,
        })
    }

    /// Owning topic.
    #[must_use]
    pub const fn topic(&self) -> &TopicArn {
        &self.topic
    }

    /// Exact AWS-compatible identity.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.value
    }

    pub(super) fn add<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        fields.scope.check(self.topic.scope())?;
        fields.add("SubscriptionArn", self.as_str())
    }

    pub(super) fn bound(topic: &TopicArn, text: &str) -> Result<Self, Error> {
        let subscription = Self::parse(topic.scope(), text)?;
        if subscription.topic() != topic {
            return Err(Error::Mismatch);
        }
        Ok(subscription)
    }
}

impl fmt::Debug for SubscriptionArn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SubscriptionArn([redacted])")
    }
}

/// A returned subscription identity is not evidence that delivery is active.
#[derive(Debug, Eq, PartialEq)]
pub enum SubscriptionIdentity {
    /// A concrete ARN, possibly still pending if ReturnSubscriptionArn was set.
    Assigned(SubscriptionArn),
    /// Confirmation is outstanding; this marker is not a usable ARN.
    Pending,
    /// Deleted marker on list operations.
    Deleted,
}

impl SubscriptionIdentity {
    pub(super) fn read(topic: &TopicArn, node: Node<'_, '_>, list: bool) -> Result<Self, Error> {
        leaf(child(node, "SubscriptionArn")?, 512, |s| match s {
            "pending confirmation" | "PendingConfirmation" => Ok(Self::Pending),
            "Deleted" if list => Ok(Self::Deleted),
            _ => Ok(Self::Assigned(SubscriptionArn::bound(topic, s)?)),
        })
    }
}
