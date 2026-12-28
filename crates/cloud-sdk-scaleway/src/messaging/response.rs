use super::{Action, Error, Fault, FaultKind, MAX_RESPONSE_BYTES, Protected, prepared::Response};
use crate::wire::{
    CodecError,
    aws_query::Service,
    xml::{Element, Field, Limits, Occurs, Schema, Slot},
};
use alloc::vec::Vec;
use cloud_sdk_sanitization::SecretBoxBytes;

pub(crate) type Node<'a, 'i> = Element<'a, 'i>;

const METADATA: Field<'static> = Field::record("ResponseMetadata", &[Field::text("RequestId")]);
const ERROR: Field<'static> = Field::record(
    "ErrorResponse",
    &[
        Field::record(
            "Error",
            &[
                Field::text("Type"),
                Field::text("Code"),
                Field::text("Message"),
                Field::text("Detail").occurs(Occurs::Optional),
            ],
        ),
        Field::text("RequestId"),
    ],
);

fn media_type(input: &str) -> bool {
    if input.len() > 128 || !input.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
        return false;
    }
    let mut parts = input.split(';').map(str::trim);
    let Some(kind) = parts.next() else {
        return false;
    };
    if !kind.eq_ignore_ascii_case("text/xml") && !kind.eq_ignore_ascii_case("application/xml") {
        return false;
    }
    if let Some(charset) = parts.next() {
        let Some((name, value)) = charset.split_once('=') else {
            return false;
        };
        if !name.trim().eq_ignore_ascii_case("charset")
            || !["utf-8", "\"utf-8\""]
                .iter()
                .any(|v| value.trim().eq_ignore_ascii_case(v))
        {
            return false;
        }
    }
    parts.next().is_none()
}

pub(crate) fn checked<T>(
    action: Action,
    fields: Option<&'static [Field<'static>]>,
    status: u16,
    content_type: &str,
    input: &[u8],
    parse: impl FnOnce(Node<'_, '_>) -> Result<T, Error>,
) -> Result<Response<T>, Error> {
    if input.len() > MAX_RESPONSE_BYTES {
        return Err(Error::Limit);
    }
    if status != 200 && !(400..600).contains(&status) {
        return Err(Error::Status(status));
    }
    if !media_type(content_type) {
        return Err(Error::MediaType);
    }
    let limits = Limits {
        max_bytes: MAX_RESPONSE_BYTES,
        max_elements: 16_384,
        max_depth: 12,
        max_text_bytes: 524_288,
    };
    // Each element consumes at least four bytes. Never allocate in proportion
    // to an untrusted count or Content-Length header.
    let count = (input.len() / 4).saturating_add(1).min(limits.max_elements);
    let mut slots = Vec::new();
    slots
        .try_reserve_exact(count)
        .map_err(|_| Error::Allocation)?;
    slots.resize(count, Slot::EMPTY);
    let namespaces: &[&str] = match action.service() {
        Service::Sqs => &["http://queue.amazonaws.com/doc/2012-11-05/"],
        Service::Sns => &[
            "http://sns.amazonaws.com/doc/2010-03-31/",
            "https://sns.amazonaws.com/doc/2010-03-31/",
        ],
    };
    let (envelope, result) = action.envelope();
    let with_result = [Field::record(result, fields.unwrap_or_default()), METADATA];
    let without_result = [METADATA];
    let shape = Field::record(
        envelope,
        if fields.is_some() {
            &with_result
        } else {
            &without_result
        },
    );
    for &namespace in namespaces {
        if status == 200 {
            match Schema::new(shape, Some(namespace), limits)?.parse(input, &mut slots) {
                Ok(root) => {
                    let request_id = identifier(child(root, "ResponseMetadata")?, "RequestId")?;
                    let result = if fields.is_some() {
                        child(root, result)?
                    } else {
                        root
                    };
                    return Ok(Response {
                        request_id,
                        value: parse(result)?,
                    });
                }
                Err(CodecError::XmlBinding) => {}
                Err(err) => return Err(err.into()),
            }
        }
        match Schema::new(ERROR, Some(namespace), limits)?.parse(input, &mut slots) {
            Ok(root) => return Err(fault(root, status)?),
            Err(CodecError::XmlBinding) => {}
            Err(err) => return Err(err.into()),
        }
    }
    if status == 200 {
        Err(Error::Mismatch)
    } else {
        Err(Error::Status(status))
    }
}

fn fault(root: Node<'_, '_>, status: u16) -> Result<Error, Error> {
    let _request = identifier(root, "RequestId")?;
    let error = child(root, "Error")?;
    let code = identifier(error, "Code")?;
    let _message = text(child(error, "Message")?, 16_384)?;
    let sender = match required(error, "Type", 16)?.raw() {
        "Sender" => true,
        "Receiver" => false,
        _ => return Err(Error::Response),
    };
    let kind = FaultKind::classify(code.raw());
    Ok(Error::Service(Fault {
        status,
        sender,
        kind,
    }))
}

pub(crate) fn child<'s, 'i>(node: Node<'s, 'i>, name: &str) -> Result<Node<'s, 'i>, Error> {
    node.single(name)?.ok_or(Error::Response)
}

pub(crate) fn leaf<T>(
    node: Node<'_, '_>,
    max: usize,
    inspect: impl FnOnce(&str) -> Result<T, Error>,
) -> Result<T, Error> {
    let value = node.value().ok_or(Error::Response)?;
    if value.decoded_len() > max {
        return Err(Error::Limit);
    }
    if let Some(plain) = value.plain() {
        return inspect(plain);
    }
    let mut scratch =
        SecretBoxBytes::try_zeroed(value.decoded_len(), max).map_err(|_| Error::Allocation)?;
    scratch.with_secret_mut(|buf| inspect(value.decode(buf)?.as_str()?))
}

pub(crate) fn text(node: Node<'_, '_>, max: usize) -> Result<Protected, Error> {
    leaf(node, max, |s| Protected::new(s, max))
}

pub(crate) fn required(node: Node<'_, '_>, field: &str, max: usize) -> Result<Protected, Error> {
    let value = text(child(node, field)?, max)?;
    if value.raw().is_empty() || value.raw().chars().any(char::is_control) {
        return Err(Error::Response);
    }
    Ok(value)
}

pub(crate) fn optional(
    node: Node<'_, '_>,
    field: &str,
    max: usize,
) -> Result<Option<Protected>, Error> {
    node.single(field)?.map(|v| text(v, max)).transpose()
}

pub(crate) fn boolean(value: &str) -> Result<bool, Error> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(Error::Response),
    }
}

pub(crate) fn number<T: core::str::FromStr>(input: &str) -> Result<T, Error> {
    if input.is_empty() || !input.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Response);
    }
    input.parse().map_err(|_| Error::Response)
}

pub(crate) fn message_id(node: Node<'_, '_>) -> Result<Protected, Error> {
    identifier(node, "MessageId")
}

pub(super) fn identifier(node: Node<'_, '_>, field: &str) -> Result<Protected, Error> {
    let id = required(node, field, 256)?;
    if !id.raw().bytes().all(|v| v.is_ascii_graphic()) {
        return Err(Error::Response);
    }
    Ok(id)
}
