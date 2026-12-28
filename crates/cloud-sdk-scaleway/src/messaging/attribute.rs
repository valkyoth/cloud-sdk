use super::{
    Error, Fields, MAX_MESSAGE_BYTES, Protected, attribute_name, binary_len, decimal, dedup_id,
    key, valid_chars,
};
use crate::wire::aws_query::Service;
use cloud_sdk::buffer::{SnapshotEncoder, encode_snapshot_bounded, measure_snapshot_bounded};
use cloud_sdk_sanitization::SecretBoxBytes;
use core::fmt;

/// One flat, typed SNS String.Array value. No raw JSON representation is accepted.
#[derive(Clone, Copy)]
pub enum ArrayValue<'a> {
    /// UTF-8 string.
    String(&'a str),
    /// Exact SNS number.
    Number(&'a str),
    /// Boolean.
    Boolean(bool),
    /// JSON null.
    Null,
}

/// One typed message attribute. Use an admitted binary codec before this layer.
#[derive(Clone, Copy)]
pub enum AttributeValue<'a> {
    /// Nonempty UTF-8 value.
    String(&'a str),
    /// Exact decimal, checked against the selected service's limits.
    Number(&'a str),
    /// Canonical standard, padded Base64 (not URL-safe).
    BinaryBase64(&'a str),
    /// SNS only. Elements are serialized with the SDK's JSON string encoder.
    StringArray(&'a [ArrayValue<'a>]),
}

/// A message attribute, distinct from SQS system attributes.
#[derive(Clone, Copy)]
pub struct Attribute<'a> {
    /// Unique, case-sensitive non-reserved name.
    pub name: &'a str,
    /// Optional SQS data type suffix without the separating dot.
    pub label: Option<&'a str>,
    /// Typed data.
    pub value: AttributeValue<'a>,
}

/// FIFO publishing needs a token or an explicit assertion that content-based
/// deduplication is enabled. No token or group ID is generated.
#[derive(Clone, Copy)]
pub enum Deduplication<'a> {
    /// Standard resource; no deduplication parameter.
    Standard,
    /// FIFO with content-based deduplication already enabled.
    ContentBased,
    /// FIFO with an explicit caller-supplied token.
    Id(&'a str),
}

/// Common publish payload. Subject is modeled separately by SNS.
#[derive(Clone, Copy)]
pub struct Message<'a> {
    /// Unencoded, nonempty message text.
    pub body: &'a str,
    /// User-defined attributes.
    pub attributes: &'a [Attribute<'a>],
    /// Resource-appropriate FIFO behavior.
    pub deduplication: Deduplication<'a>,
}

impl<'a> Message<'a> {
    /// A plain message for a standard resource.
    #[must_use]
    pub const fn standard(body: &'a str) -> Self {
        Self {
            body,
            attributes: &[],
            deduplication: Deduplication::Standard,
        }
    }
}

macro_rules! redacted {
    ($($name:ident),*) => {
        $(impl fmt::Debug for $name<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "([redacted])"))
            }
        })*
    };
}

redacted!(
    ArrayValue,
    AttributeValue,
    Attribute,
    Deduplication,
    Message
);

pub(crate) fn add_message<'a>(
    fields: &mut Fields<'a>,
    prefix: &str,
    fifo: bool,
    msg: Message<'a>,
) -> Result<usize, Error> {
    let service = fields.action.service();
    let (body_name, map, max_attrs) = match service {
        Service::Sqs => ("MessageBody", "MessageAttribute", 10),
        Service::Sns => ("Message", "MessageAttributes.entry", 100),
    };
    let mut size = msg.body.len();
    if size > MAX_MESSAGE_BYTES || msg.attributes.len() > max_attrs {
        return Err(Error::Limit);
    }
    if msg.body.is_empty() || !valid_chars(msg.body) {
        return Err(Error::Invalid);
    }
    fields.add(&key(format_args!("{prefix}{body_name}"))?, msg.body)?;
    match (fifo, msg.deduplication) {
        (false, Deduplication::Standard) | (true, Deduplication::ContentBased) => {}
        (true, Deduplication::Id(id)) if dedup_id(id) => {
            fields.add(&key(format_args!("{prefix}MessageDeduplicationId"))?, id)?;
        }
        _ => return Err(Error::Invalid),
    }
    for (i, attr) in msg.attributes.iter().enumerate() {
        if !attribute_name(attr.name) {
            return Err(Error::Invalid);
        }
        if msg.attributes.iter().take(i).any(|v| v.name == attr.name) {
            return Err(Error::Duplicate);
        }
        let index = i.checked_add(1).ok_or(Error::Limit)?;
        let base = key(format_args!("{prefix}{map}.{index}"))?;
        let n = add_attribute(fields, &base, *attr)?;
        size = size.checked_add(n).ok_or(Error::Limit)?;
        if size > MAX_MESSAGE_BYTES {
            return Err(Error::Limit);
        }
    }
    Ok(size)
}

fn add_attribute<'a>(
    fields: &mut Fields<'a>,
    base: &str,
    attr: Attribute<'a>,
) -> Result<usize, Error> {
    let service = fields.action.service();
    fields.add(&key(format_args!("{base}.Name"))?, attr.name)?;
    let string = key(format_args!("{base}.Value.StringValue"))?;
    let (kind, bytes) = match attr.value {
        AttributeValue::String(value) => {
            if value.len() > MAX_MESSAGE_BYTES || value.is_empty() || !valid_chars(value) {
                return Err(Error::Invalid);
            }
            fields.add(&string, value)?;
            ("String", value.len())
        }
        AttributeValue::Number(value) => {
            decimal(service, value)?;
            fields.add(&string, value)?;
            ("Number", value.len())
        }
        AttributeValue::BinaryBase64(value) => {
            let len = binary_len(value)?;
            fields.add(&key(format_args!("{base}.Value.BinaryValue"))?, value)?;
            ("Binary", len)
        }
        AttributeValue::StringArray(values) => {
            if service != Service::Sns {
                return Err(Error::Unsupported);
            }
            let array = encode_array(values)?;
            let len = array.raw().len();
            fields.owned(&string, array)?;
            ("String.Array", len)
        }
    };
    let data_type = key(format_args!("{base}.Value.DataType"))?;
    let kind_len = if let Some(label) = attr.label {
        if service != Service::Sqs {
            return Err(Error::Unsupported);
        }
        if label.is_empty()
            || label.len() > 249
            || !valid_chars(label)
            || label.chars().any(char::is_control)
        {
            return Err(Error::Invalid);
        }
        let name = super::render(format_args!("{kind}.{label}"), 256)?;
        let len = name.len();
        fields.owned(&data_type, Protected::from_owned(name))?;
        len
    } else {
        fields.add(&data_type, kind)?;
        kind.len()
    };
    bytes
        .checked_add(attr.name.len())
        .and_then(|n| n.checked_add(kind_len))
        .ok_or(Error::Limit)
}

fn encode_array(values: &[ArrayValue<'_>]) -> Result<Protected, Error> {
    if values.len() > 1024 {
        return Err(Error::Limit);
    }
    let len = measure_snapshot_bounded(values, MAX_MESSAGE_BYTES, Error::Limit, array)?;
    let mut storage =
        SecretBoxBytes::try_zeroed(len, MAX_MESSAGE_BYTES).map_err(|_| Error::Allocation)?;
    storage.with_secret_mut(|buf| {
        encode_snapshot_bounded(values, buf, len, Error::Limit, array)?;
        Protected::new(
            core::str::from_utf8(buf).map_err(|_| Error::Invalid)?,
            MAX_MESSAGE_BYTES,
        )
    })
}

fn array(values: &[ArrayValue<'_>], writer: &mut SnapshotEncoder<'_, Error>) -> Result<(), Error> {
    writer.byte(b'[')?;
    for (i, value) in values.iter().enumerate() {
        if i != 0 {
            writer.byte(b',')?;
        }
        match value {
            ArrayValue::String(value) => {
                if value.len() > MAX_MESSAGE_BYTES {
                    return Err(Error::Limit);
                }
                writer.json_string(value)?;
            }
            ArrayValue::Number(value) => {
                decimal(Service::Sns, value)?;
                writer.string(value)?;
            }
            ArrayValue::Boolean(value) => writer.string(if *value { "true" } else { "false" })?,
            ArrayValue::Null => writer.string("null")?,
        }
    }
    writer.byte(b']')
}
