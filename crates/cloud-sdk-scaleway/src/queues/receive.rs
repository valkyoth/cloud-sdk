use super::{Digest, QueueUrl, received_attribute::attributes};
use crate::messaging::{
    Error, Fields, MAX_MESSAGE_BYTES, Node, Protected, Scope, attribute_name, child, key,
    message_id, operation, push, text,
};
use crate::wire::xml::{Field, Occurs};
use alloc::vec::Vec;
use core::fmt;

pub use super::received_attribute::{ReceivedAttribute, ReceivedValue, SystemAttributes};

/// A queue-bound, protected receipt handle. Possession does not establish
/// that the delivery is still visible or that the handle is current.
pub struct Receipt {
    queue: QueueUrl,
    handle: Protected,
}

impl Receipt {
    /// Explicitly bind a previously obtained handle to its original queue.
    /// The caller retains cleanup responsibility for the source.
    pub fn from_handle(queue: &QueueUrl, input: &str) -> Result<Self, Error> {
        if input.is_empty() || input.len() > 4096 || !input.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::Invalid);
        }
        Ok(Self {
            queue: QueueUrl::parse(queue.scope(), queue.as_str())?,
            handle: Protected::new(input, 4096)?,
        })
    }

    /// Scoped access for explicitly authorized persistence or handoff.
    pub fn with_handle<T>(&self, inspect: impl FnOnce(&str) -> T) -> T {
        self.handle.with_text(inspect)
    }

    pub(super) fn bound(&self, queue: &QueueUrl) -> Result<&str, Error> {
        if self.queue != *queue {
            return Err(Error::Mismatch);
        }
        Ok(self.handle.raw())
    }
}

impl fmt::Debug for Receipt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Receipt([redacted])")
    }
}

/// One queue delivery. Inspect `message` before deciding how to handle the
/// receipt. Dropping this never acknowledges or renews it.
#[derive(Debug)]
pub struct Delivery {
    /// Queue-bound delivery receipt, independent of payload validation.
    pub receipt: Receipt,
    /// Checked payload or the validation failure for this delivery only.
    pub message: Result<Received, Error>,
}

/// One successfully decoded message.
#[derive(Debug)]
pub struct Received {
    /// Provider message identifier.
    pub message_id: Protected,
    /// Exact decoded body, including original significant whitespace.
    pub body: Protected,
    /// Reported body digest, not a local verification.
    pub body_md5: Digest,
    /// Reported attribute digest.
    pub attributes_md5: Option<Digest>,
    /// Requested and checked system attributes.
    pub system: SystemAttributes,
    /// Requested user attributes.
    pub attributes: Vec<ReceivedAttribute>,
}

macro_rules! names {
    ($($name:ident),*) => {
        /// Supported system metadata selectors for AttributeName.N.
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum MessageField {
            $(
                #[doc = concat!("Select ", stringify!($name), ".")]
                $name,
            )*
        }
        impl MessageField {
            /// Exact AWS Query name.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self { $(Self::$name => stringify!($name),)* }
            }
        }
    };
}

names!(
    All,
    ApproximateReceiveCount,
    MessageDeduplicationId,
    SequenceNumber,
    SenderId,
    SentTimestamp
);

/// Receive messages, possibly waiting for delivery. Changes message state
/// even though no resource configuration changes.
pub struct ReceiveMessage<'a> {
    /// Source queue.
    pub queue: &'a QueueUrl,
    /// Queue service metadata selectors. All must stand alone.
    pub system: &'a [MessageField],
    /// User selectors: exact names, prefix.*, All or .*.
    pub attributes: &'a [&'a str],
    /// 1..=10 messages. Omitting the field requests the service default of one.
    pub max_messages: Option<u8>,
    /// 0..=20 seconds. Omission retains the queue setting.
    pub wait_seconds: Option<u8>,
}

impl ReceiveMessage<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.queue.add(fields)?;
        if self.system.len() > 6 || self.attributes.len() > 10 {
            return Err(Error::Limit);
        }
        if self.system.len() > 1 && self.system.contains(&MessageField::All) {
            return Err(Error::Invalid);
        }
        for (i, attr) in self.system.iter().enumerate() {
            if self.system.iter().take(i).any(|n| n == attr) {
                return Err(Error::Duplicate);
            }
            let n = i.checked_add(1).ok_or(Error::Limit)?;
            fields.add(&key(format_args!("AttributeName.{n}"))?, attr.name())?;
        }
        for (i, &attr) in self.attributes.iter().enumerate() {
            if self.attributes.iter().take(i).any(|n| *n == attr) {
                return Err(Error::Duplicate);
            }
            if matches!(attr, "All" | ".*") {
                if self.attributes.len() != 1 {
                    return Err(Error::Invalid);
                }
            } else if attr.len() > 256 || !attribute_name(attr.strip_suffix(".*").unwrap_or(attr)) {
                return Err(Error::Invalid);
            }
            let n = i.checked_add(1).ok_or(Error::Limit)?;
            fields.add(&key(format_args!("MessageAttributeName.{n}"))?, attr)?;
        }
        if let Some(max) = self.max_messages {
            if !(1..=10).contains(&max) {
                return Err(Error::Invalid);
            }
            fields.decimal("MaxNumberOfMessages", max.into())?;
        }
        if let Some(wait) = self.wait_seconds {
            if wait > 20 {
                return Err(Error::Invalid);
            }
            fields.decimal("WaitTimeSeconds", wait.into())?;
            fields.wait = Some(wait);
        }
        Ok(())
    }

    fn parse(&self, _: Scope, result: Node<'_, '_>) -> Result<Vec<Delivery>, Error> {
        let max = usize::from(self.max_messages.unwrap_or(1));
        let mut messages: Vec<Delivery> = Vec::new();
        for message in result.children() {
            if messages.len() == max {
                return Err(Error::Mismatch);
            }
            let receipt =
                crate::messaging::leaf(child(message, "ReceiptHandle")?, 4096, |value| {
                    Receipt::from_handle(self.queue, value)
                })?;
            if messages
                .iter()
                .any(|m| m.receipt.handle.raw() == receipt.handle.raw())
            {
                return Err(Error::Duplicate);
            }
            push(
                &mut messages,
                Delivery {
                    receipt,
                    message: self.payload(message),
                },
                max,
            )?;
        }
        Ok(messages)
    }

    fn payload(&self, message: Node<'_, '_>) -> Result<Received, Error> {
        let body = text(child(message, "Body")?, MAX_MESSAGE_BYTES)?;
        if body.raw().is_empty() {
            return Err(Error::Response);
        }
        let (system, attributes) = attributes(self, message, body.raw().len())?;
        let attributes_md5 = message
            .single("MD5OfMessageAttributes")?
            .map(Digest::read)
            .transpose()?;
        if attributes_md5.is_some() && attributes.is_empty() {
            return Err(Error::Mismatch);
        }
        Ok(Received {
            message_id: message_id(message)?,
            body_md5: Digest::read(child(message, "MD5OfBody")?)?,
            body,
            system,
            attributes,
            attributes_md5,
        })
    }
}

// Check required payload fields in payload(), after isolating the receipt.
const MESSAGE: &[Field<'static>] = &[
    Field::text("MessageId").occurs(Occurs::Optional),
    Field::text("Body").occurs(Occurs::Optional),
    Field::text("ReceiptHandle"),
    Field::text("MD5OfBody").occurs(Occurs::Optional),
    Field::text("MD5OfMessageAttributes").occurs(Occurs::Optional),
    Field::record("Attribute", &[Field::text("Name"), Field::text("Value")])
        .occurs(Occurs::Repeated),
    Field::record(
        "MessageAttribute",
        &[
            Field::text("Name"),
            Field::record(
                "Value",
                &[
                    Field::text("DataType"),
                    Field::text("StringValue").occurs(Occurs::Optional),
                    Field::text("BinaryValue").occurs(Occurs::Optional),
                ],
            ),
        ],
    )
    .occurs(Occurs::Repeated),
];

operation!(
    ReceiveMessage<'_>,
    ReceiveMessage,
    Vec<Delivery>,
    &[Field::record("Message", MESSAGE).occurs(Occurs::Repeated),]
);
