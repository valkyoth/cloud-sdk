use super::TopicArn;
use crate::messaging::{
    Error, Fields, Node, Protected, Scope, boolean, child, leaf, number, operation, required,
};
use crate::wire::xml::{Field, Occurs};

/// Admitted read-only and mutable topic metadata.
#[derive(Debug, Default)]
pub struct TopicAttributes {
    /// FIFO content-based deduplication configuration.
    pub content_based_deduplication: Option<bool>,
    /// Topic type, checked against its name.
    pub fifo: Option<bool>,
    /// Project-bound account identifier.
    pub owner: Option<Protected>,
    /// Confirmed subscription count.
    pub confirmed: Option<u64>,
    /// Deleted subscription count.
    pub deleted: Option<u64>,
    /// Pending subscription count.
    pub pending: Option<u64>,
    /// Topic identity when supplied, checked against the request.
    pub topic: Option<TopicArn>,
}

/// Retrieve the admitted topic attribute map.
pub struct GetTopicAttributes<'a> {
    /// Exact topic.
    pub topic: &'a TopicArn,
}

fn set<T>(field: &mut Option<T>, value: T) -> Result<(), Error> {
    if field.replace(value).is_some() {
        return Err(Error::Duplicate);
    }
    Ok(())
}

impl GetTopicAttributes<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.topic.add(fields)
    }

    fn parse(&self, scope: Scope, node: Node<'_, '_>) -> Result<TopicAttributes, Error> {
        let mut attributes = TopicAttributes::default();
        for entry in child(node, "Attributes")?.children() {
            let name = required(entry, "key", 64)?;
            leaf(child(entry, "value")?, 512, |v| match name.raw() {
                "ContentBasedDeduplication" => {
                    let enabled = boolean(v)?;
                    if enabled && !self.topic.fifo() {
                        return Err(Error::Mismatch);
                    }
                    set(&mut attributes.content_based_deduplication, enabled)
                }
                "FifoTopic" => {
                    let fifo = boolean(v)?;
                    if fifo != self.topic.fifo() {
                        return Err(Error::Mismatch);
                    }
                    set(&mut attributes.fifo, fifo)
                }
                "Owner" => {
                    if !scope.owns(v) {
                        return Err(Error::Scope);
                    }
                    set(&mut attributes.owner, Protected::new(v, 44)?)
                }
                "SubscriptionsConfirmed" => set(&mut attributes.confirmed, number(v)?),
                "SubscriptionsDeleted" => set(&mut attributes.deleted, number(v)?),
                "SubscriptionsPending" => set(&mut attributes.pending, number(v)?),
                "TopicArn" => {
                    let arn = TopicArn::parse(scope, v)?;
                    if arn != *self.topic {
                        return Err(Error::Mismatch);
                    }
                    set(&mut attributes.topic, arn)
                }
                _ => Err(Error::Unsupported),
            })?;
        }
        Ok(attributes)
    }
}

pub(super) const ATTRIBUTES: &[Field<'static>] = &[Field::record(
    "Attributes",
    &[
        Field::record("entry", &[Field::text("key"), Field::text("value")])
            .occurs(Occurs::Repeated),
    ],
)];

operation!(
    GetTopicAttributes<'_>,
    GetTopicAttributes,
    TopicAttributes,
    ATTRIBUTES
);

/// Change the only admitted mutable topic setting. Type is creation-only.
pub struct SetTopicAttributes<'a> {
    /// FIFO topic.
    pub topic: &'a TopicArn,
    /// Explicit new content-based deduplication flag.
    pub content_based_deduplication: bool,
}

impl SetTopicAttributes<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.topic.add(fields)?;
        if !self.topic.fifo() {
            return Err(Error::Invalid);
        }
        fields.add("AttributeName", "ContentBasedDeduplication")?;
        fields.flag("AttributeValue", self.content_based_deduplication)
    }
}
operation!(SetTopicAttributes<'_>, SetTopicAttributes);
