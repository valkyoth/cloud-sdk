use super::TopicArn;
use crate::messaging::{Error, Fields, Node, Scope, child, key, operation, push, valid_name};
use crate::wire::xml::{Field, Occurs};
use alloc::vec::Vec;

/// Admitted creation-only and mutable settings.
#[derive(Clone, Copy, Debug, Default)]
pub struct TopicSettings {
    /// Explicit topic type. Must be true for a .fifo name.
    pub fifo: Option<bool>,
    /// FIFO-only content-based deduplication.
    pub content_based_deduplication: Option<bool>,
}

/// Create an SNS-compatible topic. Tags and unlisted policies are not accepted.
pub struct CreateTopic<'a> {
    /// Exact topic name, including any FIFO suffix.
    pub name: &'a str,
    /// Optional settings, never silently defaulted into the wire body.
    pub settings: TopicSettings,
}

impl CreateTopic<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        let fifo = self.name.ends_with(".fifo");
        if !valid_name(self.name, 256)
            || self.settings.fifo.unwrap_or(false) != fifo
            || (!fifo && self.settings.content_based_deduplication.is_some())
        {
            return Err(Error::Invalid);
        }
        fields.add("Name", self.name)?;
        let mut i = 0_usize;
        for (attr, flag) in [
            ("FifoTopic", self.settings.fifo),
            (
                "ContentBasedDeduplication",
                self.settings.content_based_deduplication,
            ),
        ] {
            if let Some(value) = flag {
                i = i.checked_add(1).ok_or(Error::Limit)?;
                fields.add(&key(format_args!("Attributes.entry.{i}.key"))?, attr)?;
                fields.flag(&key(format_args!("Attributes.entry.{i}.value"))?, value)?;
            }
        }
        Ok(())
    }

    fn parse(&self, scope: Scope, node: Node<'_, '_>) -> Result<TopicArn, Error> {
        let arn = TopicArn::read(scope, node)?;
        if arn.name() != self.name {
            return Err(Error::Mismatch);
        }
        Ok(arn)
    }
}
operation!(
    CreateTopic<'_>,
    CreateTopic,
    TopicArn,
    &[Field::text("TopicArn")]
);

/// Delete an exact topic and end its subscriptions.
pub struct DeleteTopic<'a> {
    /// Topic being permanently deleted.
    pub topic: &'a TopicArn,
}

impl DeleteTopic<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.topic.add(fields)
    }
}
operation!(DeleteTopic<'_>, DeleteTopic);

/// List topics in the bound scope. Neither request nor response permits NextToken.
pub struct ListTopics;

impl ListTopics {
    fn fields(&self, _: &mut Fields<'_>) -> Result<(), Error> {
        Ok(())
    }

    fn parse(&self, scope: Scope, node: Node<'_, '_>) -> Result<Vec<TopicArn>, Error> {
        let mut topics = Vec::new();
        for entry in child(node, "Topics")?.children() {
            let topic = TopicArn::read(scope, entry)?;
            if topics.contains(&topic) {
                return Err(Error::Duplicate);
            }
            push(&mut topics, topic, 1000)?;
        }
        Ok(topics)
    }
}
operation!(
    ListTopics,
    ListTopics,
    Vec<TopicArn>,
    &[Field::record(
        "Topics",
        &[Field::record("member", &[Field::text("TopicArn")]).occurs(Occurs::Repeated),]
    ),]
);
