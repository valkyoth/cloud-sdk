use super::{QueueUrl, QueueVisibility, Receipt};
use crate::messaging::{
    Batch, Entry, Error, FAILURE, Fields, Node, Scope, batch_ids, decode_batch, key, operation,
};
use crate::wire::xml::{Field, Occurs};

/// Acknowledge one previously delivered message.
pub struct DeleteMessage<'a> {
    /// Source queue.
    pub queue: &'a QueueUrl,
    /// Receipt from this queue.
    pub receipt: &'a Receipt,
}

impl DeleteMessage<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.queue.add(fields)?;
        fields.add("ReceiptHandle", self.receipt.bound(self.queue)?)
    }
}
operation!(DeleteMessage<'_>, DeleteMessage);

/// Acknowledge 1..=10 distinct queue-bound receipts.
pub struct DeleteMessageBatch<'a> {
    /// Common source queue.
    pub queue: &'a QueueUrl,
    /// Unique IDs and receipt handles.
    pub entries: &'a [Entry<'a, &'a Receipt>],
}

impl DeleteMessageBatch<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.queue.add(fields)?;
        batch_ids(self.entries)?;
        for (i, entry) in self.entries.iter().enumerate() {
            let handle = entry.value.bound(self.queue)?;
            if self
                .entries
                .iter()
                .take(i)
                .any(|e| e.value.bound(self.queue) == Ok(handle))
            {
                return Err(Error::Duplicate);
            }
            let n = i.checked_add(1).ok_or(Error::Limit)?;
            let prefix = key(format_args!("DeleteMessageBatchRequestEntry.{n}"))?;
            fields.add(&key(format_args!("{prefix}.Id"))?, entry.id)?;
            fields.add(&key(format_args!("{prefix}.ReceiptHandle"))?, handle)?;
        }
        Ok(())
    }

    fn parse(&self, _: Scope, result: Node<'_, '_>) -> Result<Batch<()>, Error> {
        decode_batch(
            self.entries,
            result,
            Some("DeleteMessageBatchResultEntry"),
            |_, _| Ok(()),
        )
    }
}
operation!(
    DeleteMessageBatch<'_>,
    DeleteMessageBatch,
    Batch<()>,
    &[
        Field::record("DeleteMessageBatchResultEntry", &[Field::text("Id")])
            .occurs(Occurs::Repeated),
        Field::record("BatchResultErrorEntry", FAILURE).occurs(Occurs::Repeated),
    ]
);

/// The only two visibility values admitted by Scaleway. Revalidation of a
/// concurrently changed timeout remains the server's responsibility.
#[derive(Clone, Copy, Debug)]
pub enum Visibility<'a> {
    /// Make the message visible immediately (zero seconds).
    Release,
    /// Restore the same queue's previously observed timeout.
    Current(&'a QueueVisibility),
}

impl Visibility<'_> {
    fn seconds(self, queue: &QueueUrl) -> Result<u32, Error> {
        match self {
            Self::Release => Ok(0),
            Self::Current(timeout) => timeout.for_queue(queue),
        }
    }
}

/// Modify one delivered message's visibility.
pub struct ChangeMessageVisibility<'a> {
    /// The original queue.
    pub queue: &'a QueueUrl,
    /// Delivery receipt.
    pub receipt: &'a Receipt,
    /// Explicit release or current timeout.
    pub visibility: Visibility<'a>,
}

impl ChangeMessageVisibility<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.queue.add(fields)?;
        fields.add("ReceiptHandle", self.receipt.bound(self.queue)?)?;
        fields.decimal("VisibilityTimeout", self.visibility.seconds(self.queue)?)
    }
}
operation!(ChangeMessageVisibility<'_>, ChangeMessageVisibility);

/// One batch visibility update.
pub struct VisibilityChange<'a> {
    /// Receipt for this delivery.
    pub receipt: &'a Receipt,
    /// The pinned batch shape permits omission. Explicit values are restricted
    /// exactly as for [ChangeMessageVisibility].
    pub visibility: Option<Visibility<'a>>,
}

/// Change 1..=10 distinct receipt visibility settings with checked results.
pub struct ChangeMessageVisibilityBatch<'a> {
    /// Common source queue.
    pub queue: &'a QueueUrl,
    /// Unique IDs and receipt changes.
    pub entries: &'a [Entry<'a, VisibilityChange<'a>>],
}

impl ChangeMessageVisibilityBatch<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.queue.add(fields)?;
        batch_ids(self.entries)?;
        for (i, entry) in self.entries.iter().enumerate() {
            let handle = entry.value.receipt.bound(self.queue)?;
            if self
                .entries
                .iter()
                .take(i)
                .any(|e| e.value.receipt.bound(self.queue) == Ok(handle))
            {
                return Err(Error::Duplicate);
            }
            let n = i.checked_add(1).ok_or(Error::Limit)?;
            // The MDX says ResultEntry under Request. The pinned botocore
            // input shape and AWS Query protocol both use RequestEntry.
            let prefix = key(format_args!("ChangeMessageVisibilityBatchRequestEntry.{n}"))?;
            fields.add(&key(format_args!("{prefix}.Id"))?, entry.id)?;
            fields.add(&key(format_args!("{prefix}.ReceiptHandle"))?, handle)?;
            if let Some(timeout) = entry.value.visibility {
                fields.decimal(
                    &key(format_args!("{prefix}.VisibilityTimeout"))?,
                    timeout.seconds(self.queue)?,
                )?;
            }
        }
        Ok(())
    }

    fn parse(&self, _: Scope, result: Node<'_, '_>) -> Result<Batch<()>, Error> {
        decode_batch(
            self.entries,
            result,
            Some("ChangeMessageVisibilityBatchResultEntry"),
            |_, _| Ok(()),
        )
    }
}
operation!(
    ChangeMessageVisibilityBatch<'_>,
    ChangeMessageVisibilityBatch,
    Batch<()>,
    &[
        Field::record(
            "ChangeMessageVisibilityBatchResultEntry",
            &[Field::text("Id")]
        )
        .occurs(Occurs::Repeated),
        Field::record("BatchResultErrorEntry", FAILURE).occurs(Occurs::Repeated),
    ]
);
