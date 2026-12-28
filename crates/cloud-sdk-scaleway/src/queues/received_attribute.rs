use super::{MessageField, ReceiveMessage};
use crate::messaging::{
    Error, MAX_MESSAGE_BYTES, Node, Protected, attribute_name, binary_len, child, decimal,
    dedup_id, number, optional, push, required,
};
use crate::wire::aws_query::Service;
use alloc::vec::Vec;

/// Admitted, requested queue service metadata.
#[derive(Debug, Default)]
pub struct SystemAttributes {
    /// Number of deliveries reported by the provider.
    pub approximate_receive_count: Option<u64>,
    /// FIFO deduplication token.
    pub deduplication_id: Option<Protected>,
    /// Exact sequence number.
    pub sequence_number: Option<u128>,
    /// Sender identity, not a local authority.
    pub sender_id: Option<Protected>,
    /// Unix milliseconds.
    pub sent_timestamp: Option<u64>,
}

/// Mutually exclusive SQS message attribute values.
#[derive(Debug)]
pub enum ReceivedValue {
    /// UTF-8 string.
    String(Protected),
    /// Validated decimal kept in its original spelling.
    Number(Protected),
    /// Validated canonical Base64, still encoded.
    BinaryBase64(Protected),
}

/// A single checked user-defined attribute.
#[derive(Debug)]
pub struct ReceivedAttribute {
    /// Case-sensitive attribute name.
    pub name: Protected,
    /// Optional custom type label.
    pub label: Option<Protected>,
    /// The matching typed value.
    pub value: ReceivedValue,
}

pub(super) fn attributes(
    request: &ReceiveMessage<'_>,
    node: Node<'_, '_>,
    mut bytes: usize,
) -> Result<(SystemAttributes, Vec<ReceivedAttribute>), Error> {
    let mut system = SystemAttributes::default();
    let mut attrs: Vec<ReceivedAttribute> = Vec::new();
    for entry in node.children() {
        match entry.name() {
            "Attribute" => system.insert(request, entry)?,
            "MessageAttribute" => {
                let name = required(entry, "Name", 256)?;
                if !attribute_name(name.raw())
                    || !request.attributes.iter().any(|&selector| {
                        matches!(selector, "All" | ".*")
                            || selector == name.raw()
                            || selector
                                .strip_suffix('*')
                                .is_some_and(|p| name.raw().starts_with(p))
                    })
                {
                    return Err(Error::Mismatch);
                }
                if attrs.iter().any(|v| v.name.raw() == name.raw()) {
                    return Err(Error::Duplicate);
                }
                let (attr, size) = user_attribute(name, child(entry, "Value")?)?;
                bytes = bytes.checked_add(size).ok_or(Error::Limit)?;
                if bytes > MAX_MESSAGE_BYTES {
                    return Err(Error::Limit);
                }
                push(&mut attrs, attr, 10)?;
            }
            _ => {}
        }
    }
    Ok((system, attrs))
}

impl SystemAttributes {
    fn insert(&mut self, request: &ReceiveMessage<'_>, entry: Node<'_, '_>) -> Result<(), Error> {
        let name = required(entry, "Name", 64)?;
        if !request
            .system
            .iter()
            .any(|v| *v == MessageField::All || v.name() == name.raw())
        {
            return Err(Error::Mismatch);
        }
        let value = required(entry, "Value", 256)?;
        let duplicate = match name.raw() {
            "ApproximateReceiveCount" => {
                let n = number(value.raw())?;
                if n == 0 {
                    return Err(Error::Response);
                }
                self.approximate_receive_count.replace(n).is_some()
            }
            "MessageDeduplicationId" if request.queue.fifo() && dedup_id(value.raw()) => {
                self.deduplication_id.replace(value).is_some()
            }
            "SequenceNumber" if request.queue.fifo() => {
                self.sequence_number.replace(number(value.raw())?).is_some()
            }
            "SenderId" => self.sender_id.replace(value).is_some(),
            "SentTimestamp" => self.sent_timestamp.replace(number(value.raw())?).is_some(),
            _ => return Err(Error::Unsupported),
        };
        if duplicate {
            return Err(Error::Duplicate);
        }
        Ok(())
    }
}

fn user_attribute(
    name: Protected,
    node: Node<'_, '_>,
) -> Result<(ReceivedAttribute, usize), Error> {
    let data_type = required(node, "DataType", 256)?;
    let (kind, label) = match data_type.raw().split_once('.') {
        Some((_, "")) => return Err(Error::Response),
        Some((kind, label)) => (kind, Some(Protected::new(label, 255)?)),
        None => (data_type.raw(), None),
    };
    let string = optional(node, "StringValue", MAX_MESSAGE_BYTES)?;
    let binary = optional(node, "BinaryValue", 349_528)?;
    let (value, len) = match (kind, string, binary) {
        ("String", Some(value), None) if !value.raw().is_empty() => {
            let len = value.raw().len();
            (ReceivedValue::String(value), len)
        }
        ("Number", Some(value), None) => {
            decimal(Service::Sqs, value.raw())?;
            let len = value.raw().len();
            (ReceivedValue::Number(value), len)
        }
        ("Binary", None, Some(value)) => {
            let len = binary_len(value.raw())?;
            (ReceivedValue::BinaryBase64(value), len)
        }
        _ => return Err(Error::Response),
    };
    let size = len
        .checked_add(name.raw().len())
        .and_then(|n| n.checked_add(data_type.raw().len()))
        .ok_or(Error::Limit)?;
    Ok((ReceivedAttribute { name, label, value }, size))
}
