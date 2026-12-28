use super::TopicArn;
use crate::messaging::{
    Batch, Entry, Error, FAILURE, Fields, MAX_MESSAGE_BYTES, Message, Node, Protected, Scope,
    add_message, batch_ids, decode_batch, key, leaf, message_id, number, operation,
};
use crate::wire::xml::{Field, Occurs};
use core::fmt;

/// One message for all subscribers. No targeting, message structure or
/// per-protocol overrides are admitted.
#[derive(Clone, Copy)]
pub struct Publication<'a> {
    /// Message text, typed attributes and FIFO behavior.
    pub message: Message<'a>,
    /// Optional UTF-8 subject, fewer than 100 characters and no line breaks.
    pub subject: Option<&'a str>,
}

impl fmt::Debug for Publication<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Publication([redacted])")
    }
}

impl<'a> Publication<'a> {
    fn add(self, fields: &mut Fields<'a>, prefix: &str, topic: &TopicArn) -> Result<usize, Error> {
        let mut size = add_message(fields, prefix, topic.fifo(), self.message)?;
        if let Some(subject) = self.subject {
            if subject.len() > 396
                || subject.chars().count() >= 100
                || subject
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
            {
                return Err(Error::Invalid);
            }
            size = size.checked_add(subject.len()).ok_or(Error::Limit)?;
            if size > MAX_MESSAGE_BYTES {
                return Err(Error::Limit);
            }
            fields.add(&key(format_args!("{prefix}Subject"))?, subject)?;
        }
        Ok(size)
    }
}

/// Publish to one explicitly selected topic.
pub struct Publish<'a> {
    /// Project- and region-bound topic.
    pub topic: &'a TopicArn,
    /// Message and optional subject.
    pub publication: Publication<'a>,
}

/// A single accepted publish, not a delivery receipt.
#[derive(Debug)]
pub struct Published {
    /// Service-issued message identifier.
    pub message_id: Protected,
}

impl Publish<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.topic.add(fields)?;
        self.publication.add(fields, "", self.topic)?;
        Ok(())
    }

    fn parse(&self, _: Scope, result: Node<'_, '_>) -> Result<Published, Error> {
        Ok(Published {
            message_id: message_id(result)?,
        })
    }
}
operation!(Publish<'_>, Publish, Published, &[Field::text("MessageId")]);

/// Publish up to ten entries with explicitly correlated per-message outcomes.
pub struct PublishBatch<'a> {
    /// Common topic.
    pub topic: &'a TopicArn,
    /// Unique IDs and messages.
    pub entries: &'a [Entry<'a, Publication<'a>>],
}

/// One successful PublishBatch result. Unlike Publish, the admitted batch
/// result shape can include a FIFO sequence number.
#[derive(Debug)]
pub struct PublishedEntry {
    /// Service-issued message identifier.
    pub message_id: Protected,
    /// Optional exact FIFO sequence.
    pub sequence_number: Option<u128>,
}

impl PublishBatch<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.topic.add(fields)?;
        batch_ids(self.entries)?;
        let mut total = 0_usize;
        for (i, entry) in self.entries.iter().enumerate() {
            let n = i.checked_add(1).ok_or(Error::Limit)?;
            let prefix = key(format_args!("PublishBatchRequestEntries.member.{n}."))?;
            fields.add(&key(format_args!("{prefix}Id"))?, entry.id)?;
            let len = entry.value.add(fields, &prefix, self.topic)?;
            total = total.checked_add(len).ok_or(Error::Limit)?;
            if total > MAX_MESSAGE_BYTES {
                return Err(Error::Limit);
            }
        }
        Ok(())
    }

    fn parse(&self, _: Scope, result: Node<'_, '_>) -> Result<Batch<PublishedEntry>, Error> {
        decode_batch(self.entries, result, None, |_, member| {
            let sequence_number = member
                .single("SequenceNumber")?
                .map(|v| leaf(v, 39, number))
                .transpose()?;
            if sequence_number.is_some() && !self.topic.fifo() {
                return Err(Error::Mismatch);
            }
            Ok(PublishedEntry {
                message_id: message_id(member)?,
                sequence_number,
            })
        })
    }
}

operation!(
    PublishBatch<'_>,
    PublishBatch,
    Batch<PublishedEntry>,
    &[
        Field::record(
            "Successful",
            &[Field::record(
                "member",
                &[
                    Field::text("Id"),
                    Field::text("MessageId"),
                    Field::text("SequenceNumber").occurs(Occurs::Optional),
                ]
            )
            .occurs(Occurs::Repeated),]
        )
        .occurs(Occurs::Optional),
        Field::record(
            "Failed",
            &[Field::record("member", FAILURE).occurs(Occurs::Repeated)]
        )
        .occurs(Occurs::Optional),
    ]
);
