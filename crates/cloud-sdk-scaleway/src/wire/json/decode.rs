use super::{CodecError as Error, Node, SecretString, Value, Vec};
use cloud_sdk::incremental_json::{
    IncrementalJsonDecoder, IncrementalJsonError, IncrementalJsonEvent as Event,
    IncrementalJsonLimits, IncrementalJsonProgress, IncrementalJsonVisitor, VisitControl,
};
use cloud_sdk_sanitization::{SecretStringAppendError, try_append_secret_string};

/// Decode exactly one JSON document, rejecting duplicate decoded keys at every level.
///
/// The caller's byte limit can narrow the 8 MiB hard ceiling. Additional ceilings:
/// 32 containers of nesting, 32,768 values, 8,192 items per array, 512 fields
/// per object, 1,024 bytes per name, 1 MiB per string, and 128-byte numbers.
/// The core token, field and exponent limits also apply.
pub fn decode(bytes: &[u8], maximum: usize) -> Result<Value, Error> {
    let limits = IncrementalJsonLimits::DEFAULT
        .with_input_bytes(maximum.min(8_388_608))
        .and_then(|l| l.with_depth(32))
        .and_then(|l| l.with_object_fields(512))
        .map_err(|_| Error::Limit)?;
    if bytes.len() > maximum {
        return Err(Error::Limit);
    }
    let mut decoder = IncrementalJsonDecoder::with_limits(limits);
    let mut tree = Builder::default();
    decoder.push(bytes, &mut tree).map_err(classify)?;
    if decoder.finish(&mut tree).map_err(classify)? != IncrementalJsonProgress::Complete
        || tree.string.is_some()
        || !tree.stack.is_empty()
    {
        return Err(Error::Truncated);
    }
    tree.root.ok_or(Error::InvalidJson)
}

fn classify(error: IncrementalJsonError<Error>) -> Error {
    use IncrementalJsonError::*;
    match error {
        InputLimit | FieldLimit | TokenLimit | NumberLimit | StringLimit | DepthLimit
        | ObjectFieldLimit | ExponentLimit => Error::Limit,
        Allocation => Error::Allocation,
        DuplicateKey => Error::Duplicate,
        IncompleteDocument => Error::Truncated,
        InvalidUtf8 => Error::InvalidUtf8,
        Visitor(error) => error,
        _ => Error::InvalidJson,
    }
}

fn append(text: &mut SecretString, fragment: &str, max: usize) -> Result<(), Error> {
    try_append_secret_string(text, fragment, max).map_err(|error| match error {
        SecretStringAppendError::Allocation => Error::Allocation,
        SecretStringAppendError::InvalidUtf8 => Error::InvalidUtf8,
        _ => Error::Limit,
    })
}

fn protect(fragment: &str, max: usize) -> Result<SecretString, Error> {
    let mut text = SecretString::empty();
    append(&mut text, fragment, max)?;
    Ok(text)
}

fn push<T>(out: &mut Vec<T>, item: T, max: usize) -> Result<(), Error> {
    if out.len() >= max {
        return Err(Error::Limit);
    }
    let extra = 1;
    #[cfg(test)]
    let extra = crate::allocation::Site::Json.additional(out, extra);
    out.try_reserve(extra).map_err(|_| Error::Allocation)?;
    out.push(item);
    Ok(())
}

#[derive(Default)]
struct Builder {
    root: Option<Value>,
    stack: Vec<(Node, Option<SecretString>)>,
    string: Option<SecretString>,
    values: usize,
}

impl Builder {
    fn insert(&mut self, node: Node) -> Result<(), Error> {
        self.values = self
            .values
            .checked_add(1)
            .filter(|n| *n <= super::MAX_JSON_VALUES)
            .ok_or(Error::Limit)?;
        let value = Value(node);
        match self.stack.last_mut() {
            Some((Node::Array(array), None)) => push(array, value, 8192),
            Some((Node::Object(object), key)) => {
                push(object, (key.take().ok_or(Error::InvalidJson)?, value), 512)
            }
            None if self.root.is_none() => {
                self.root = Some(value);
                Ok(())
            }
            _ => Err(Error::InvalidJson),
        }
    }
}

impl IncrementalJsonVisitor for Builder {
    type Error = Error;

    fn visit(&mut self, event: Event<'_>) -> Result<VisitControl, Self::Error> {
        match event {
            Event::Null => self.insert(Node::Null)?,
            Event::Bool(value) => self.insert(Node::Boolean(value))?,
            Event::Number(text) => self.insert(Node::Number(protect(text, 128)?))?,
            Event::Key(name) => {
                let Some((Node::Object(_), key @ None)) = self.stack.last_mut() else {
                    return Err(Error::InvalidJson);
                };
                *key = Some(protect(name, 1024)?);
            }
            Event::StartObject => push(&mut self.stack, (Node::Object(Vec::new()), None), 32)?,
            Event::StartArray => push(&mut self.stack, (Node::Array(Vec::new()), None), 32)?,
            Event::EndObject | Event::EndArray => {
                let Some((container, None)) = self.stack.pop() else {
                    return Err(Error::InvalidJson);
                };
                self.insert(container)?;
            }
            Event::StringStart => self.string = Some(SecretString::empty()),
            Event::StringFragment(fragment) => {
                append(
                    self.string.as_mut().ok_or(Error::InvalidJson)?,
                    fragment,
                    1_048_576,
                )?;
            }
            Event::StringEnd => {
                let text = self.string.take().ok_or(Error::InvalidJson)?;
                self.insert(Node::Text(text))?;
            }
            _ => return Err(Error::InvalidJson),
        }
        Ok(VisitControl::Continue)
    }
}
