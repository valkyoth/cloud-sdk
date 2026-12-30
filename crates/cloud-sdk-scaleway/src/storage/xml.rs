use crate::wire::{
    CodecError,
    xml::{Element, Field, Limits, Occurs, Schema, Slot},
};

use super::{Bytes, Code, Error, Result, Text, text::reserve};

pub(super) const NAMESPACE: &str = "http://s3.amazonaws.com/doc/2006-03-01/";
pub(super) const DOCUMENT_LIMIT: usize = 2 * 1024 * 1024;
const ELEMENT_LIMIT: usize = 24_000;
pub(super) type Node<'a, 'b> = Element<'a, 'b>;

pub(super) const fn opt(name: &str) -> Field<'_> {
    Field::text(name).occurs(Occurs::Optional)
}

pub(super) fn document<T>(
    input: &[u8],
    root: Field<'_>,
    decode: impl FnOnce(Node<'_, '_>) -> Result<T>,
) -> Result<T> {
    document_ns(input, root, None, decode)
}

// Absence of a namespace is common in Scaleway responses. Never accept a
// foreign namespace or strip arbitrary prefix declarations.
pub(super) fn document_ns<T>(
    input: &[u8],
    root: Field<'_>,
    legacy: Option<&str>,
    decode: impl FnOnce(Node<'_, '_>) -> Result<T>,
) -> Result<T> {
    if input.len() > DOCUMENT_LIMIT {
        return Err(Error::Limit);
    }
    let count = ELEMENT_LIMIT.min(input.len() / 4);
    let mut slots = reserve(count)?;
    slots.resize(count, Slot::EMPTY);
    let limits = Limits {
        max_bytes: DOCUMENT_LIMIT,
        max_elements: count,
        max_depth: 16,
        max_text_bytes: 64 * 1024,
    };
    for namespace in [Some(NAMESPACE), None, legacy] {
        let schema = Schema::new(root, namespace, limits)?;
        match schema.parse(input, &mut slots) {
            Ok(element) => return decode(element),
            Err(CodecError::XmlBinding) => {}
            Err(other) => return Err(other.into()),
        }
    }
    Err(Error::Response)
}

pub(super) fn value(node: Node<'_, '_>) -> Result<Text> {
    let v = node.value().ok_or(Error::Response)?;
    if let Some(raw) = v.plain() {
        return Text::copy(raw);
    }
    let mut bytes = Bytes::zeroed(v.decoded_len())?;
    let decoded = v.decode(&mut bytes.0)?;
    Text::copy(decoded.as_str()?)
}

pub(super) fn required(parent: Node<'_, '_>, name: &str) -> Result<Text> {
    value(parent.single(name)?.ok_or(Error::Response)?)
}

pub(super) fn failure(status: u16, body: &[u8]) -> Result<Error> {
    let code = if body.is_empty() {
        match status {
            304 | 412 => Code::Precondition,
            301..=303 | 305..=399 => Code::Region,
            401 | 403 => Code::Denied,
            404 => Code::Missing,
            409 => Code::Conflict,
            429 => Code::Throttled,
            _ => Code::Other,
        }
    } else {
        document(
            body,
            Field::record(
                "Error",
                &[
                    Field::text("Code"),
                    opt("Message"),
                    opt("Resource"),
                    opt("RequestId"),
                    opt("HostId"),
                    opt("BucketName"),
                    opt("Key"),
                    opt("VersionId"),
                    opt("UploadId"),
                    opt("Region"),
                    opt("Endpoint"),
                    opt("ArgumentName"),
                    opt("ArgumentValue"),
                    opt("Condition"),
                    opt("RangeRequested"),
                    opt("ActualObjectSize"),
                    opt("ExpectedDigest"),
                    opt("CalculatedDigest"),
                    opt("PartNumber"),
                    opt("ETag"),
                    opt("RequestID"),
                    opt("ServerTime"),
                ],
            ),
            |root| {
                let code = required(root, "Code")?;
                if code.as_str().is_empty() {
                    return Err(Error::Response);
                }
                Ok(classify(code.as_str()))
            },
        )?
    };
    Ok(Error::Service { status, code })
}

pub(super) fn classify(code: &str) -> Code {
    match code {
        "AccessDenied" | "SignatureDoesNotMatch" | "InvalidAccessKeyId" => Code::Denied,
        "NoSuchBucket" | "NoSuchKey" | "NoSuchVersion" | "NoSuchUpload" => Code::Missing,
        "BucketAlreadyExists"
        | "BucketAlreadyOwnedByYou"
        | "BucketNotEmpty"
        | "OperationAborted"
        | "InvalidPartOrder"
        | "InvalidPart" => Code::Conflict,
        "PreconditionFailed" => Code::Precondition,
        "AuthorizationHeaderMalformed"
        | "PermanentRedirect"
        | "TemporaryRedirect"
        | "IncorrectEndpoint" => Code::Region,
        "BadDigest" | "InvalidDigest" | "XAmzContentSHA256Mismatch" => Code::Digest,
        "SlowDown" | "Throttling" => Code::Throttled,
        _ => Code::Other,
    }
}

pub(super) fn child<'s, 'i>(node: Node<'s, 'i>, name: &str) -> Result<Node<'s, 'i>> {
    node.single(name)?.ok_or(Error::Response)
}

pub(super) fn optional(parent: Node<'_, '_>, name: &str) -> Result<Option<Text>> {
    parent.single(name)?.map(value).transpose()
}

pub(super) fn number<T: core::str::FromStr>(node: Node<'_, '_>) -> Result<T> {
    let v = value(node)?;
    let v = v.as_str();
    if !v.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Response);
    }
    v.parse().map_err(|_| Error::Response)
}

pub(super) fn many<T>(
    parent: Node<'_, '_>,
    name: &str,
    max: usize,
    mut parse: impl FnMut(Node<'_, '_>) -> Result<T>,
) -> Result<alloc::vec::Vec<T>> {
    let count = parent.children().filter(|n| n.name() == name).count();
    if count > max {
        return Err(Error::Limit);
    }
    let mut items = reserve(count)?;
    for item in parent.children().filter(|n| n.name() == name) {
        items.push(parse(item)?);
    }
    Ok(items)
}
