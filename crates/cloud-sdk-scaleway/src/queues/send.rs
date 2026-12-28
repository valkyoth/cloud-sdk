use super::QueueUrl;
use crate::messaging::{
    Batch, Entry, Error, FAILURE, Fields, Message, Node, Protected, Scope, add_message, batch_ids,
    child, decode_batch, key, leaf, message_id, number, operation,
};
use crate::wire::xml::{Field, Occurs};
use core::fmt;

/// A syntactically checked provider MD5 report. This does not claim that the
/// digest was recomputed and is not an authentication mechanism.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Digest([u8; 32]);

impl Digest {
    pub(super) fn read(node: Node<'_, '_>) -> Result<Self, Error> {
        leaf(node, 32, |s| {
            if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(Error::Response);
            }
            let mut raw: [u8; 32] = s.as_bytes().try_into().map_err(|_| Error::Response)?;
            raw.make_ascii_lowercase();
            Ok(Self(raw))
        })
    }

    /// The provider's report as lowercase hexadecimal.
    #[must_use]
    pub fn as_hex(&self) -> &str {
        core::str::from_utf8(&self.0).unwrap_or_default()
    }
}

impl fmt::Debug for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Digest([redacted])")
    }
}

/// A checked SendMessage result, also used for successful batch entries.
#[derive(Debug)]
pub struct Sent {
    /// Service-issued message ID.
    pub message_id: Protected,
    /// Reported body digest.
    pub body_md5: Digest,
    /// Reported message attribute digest.
    pub attributes_md5: Option<Digest>,
    /// Optional FIFO sequence number, parsed exactly.
    pub sequence_number: Option<u128>,
}

const SENT: &[Field<'static>] = &[
    Field::text("MessageId"),
    Field::text("MD5OfMessageBody"),
    Field::text("MD5OfMessageAttributes").occurs(Occurs::Optional),
    Field::text("SequenceNumber").occurs(Occurs::Optional),
];

fn sent(message: Message<'_>, fifo: bool, result: Node<'_, '_>) -> Result<Sent, Error> {
    let attributes_md5 = result
        .single("MD5OfMessageAttributes")?
        .map(Digest::read)
        .transpose()?;
    let sequence_number = result
        .single("SequenceNumber")?
        .map(|node| leaf(node, 39, number))
        .transpose()?;
    if (attributes_md5.is_some() && message.attributes.is_empty())
        || (sequence_number.is_some() && !fifo)
    {
        return Err(Error::Mismatch);
    }
    Ok(Sent {
        message_id: message_id(result)?,
        body_md5: Digest::read(child(result, "MD5OfMessageBody")?)?,
        attributes_md5,
        sequence_number,
    })
}

/// Enqueue one message. No delay, group or system-attribute fields are admitted.
pub struct SendMessage<'a> {
    /// Destination bound to the intent's project and region.
    pub queue: &'a QueueUrl,
    /// Body, attributes and deduplication selection.
    pub message: Message<'a>,
}

impl SendMessage<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.queue.add(fields)?;
        add_message(fields, "", self.queue.fifo(), self.message)?;
        Ok(())
    }

    fn parse(&self, _: Scope, result: Node<'_, '_>) -> Result<Sent, Error> {
        sent(self.message, self.queue.fifo(), result)
    }
}
operation!(SendMessage<'_>, SendMessage, Sent, SENT);

/// Enqueue 1..=10 messages. A successful envelope may contain failures.
pub struct SendMessageBatch<'a> {
    /// Common destination.
    pub queue: &'a QueueUrl,
    /// Distinct ID and payload per entry.
    pub entries: &'a [Entry<'a, Message<'a>>],
}

impl SendMessageBatch<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.queue.add(fields)?;
        batch_ids(self.entries)?;
        let mut total = 0_usize;
        for (index, entry) in self.entries.iter().enumerate() {
            let n = index.checked_add(1).ok_or(Error::Limit)?;
            let prefix = key(format_args!("SendMessageBatchRequestEntry.{n}."))?;
            fields.add(&key(format_args!("{prefix}Id"))?, entry.id)?;
            let bytes = add_message(fields, &prefix, self.queue.fifo(), entry.value)?;
            total = total.checked_add(bytes).ok_or(Error::Limit)?;
            if total > 1_048_576 {
                return Err(Error::Limit);
            }
        }
        Ok(())
    }

    fn parse(&self, _: Scope, result: Node<'_, '_>) -> Result<Batch<Sent>, Error> {
        decode_batch(
            self.entries,
            result,
            Some("SendMessageBatchResultEntry"),
            |message, item| sent(*message, self.queue.fifo(), item),
        )
    }
}

operation!(
    SendMessageBatch<'_>,
    SendMessageBatch,
    Batch<Sent>,
    &[
        Field::record(
            "SendMessageBatchResultEntry",
            &[
                Field::text("Id"),
                Field::text("MessageId"),
                Field::text("MD5OfMessageBody"),
                Field::text("MD5OfMessageAttributes").occurs(Occurs::Optional),
                Field::text("SequenceNumber").occurs(Occurs::Optional),
            ]
        )
        .occurs(Occurs::Repeated),
        Field::record("BatchResultErrorEntry", FAILURE).occurs(Occurs::Repeated),
    ]
);
