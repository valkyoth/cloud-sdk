use crate::messaging::{Error, Fields, Node, Protected, QueueArn, Scope, required};
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};

const ENDPOINT_BYTES: usize = 2048;

/// An explicit caller assertion of a public function in the bound project.
/// The URL proves its regional host, not ownership or public accessibility.
pub struct FunctionEndpoint<'a> {
    scope: Scope,
    url: &'a str,
}

impl<'a> FunctionEndpoint<'a> {
    /// Admit only the canonical public function host in this region. The caller
    /// must establish project ownership and public visibility separately.
    pub fn public(scope: Scope, url: &'a str) -> Result<Self, Error> {
        check_function(scope, url)?;
        Ok(Self { scope, url })
    }
}

/// The three protocol/endpoint pairs admitted by the provider support table.
/// These are data for Subscribe, never SDK transport destinations.
pub enum Endpoint<'a> {
    /// Explicit plain HTTP callback on a canonical, multi-label DNS host.
    Http(&'a str),
    /// A queue in the same project and region.
    Queue(&'a QueueArn),
    /// The public URL of a Scaleway Serverless Function.
    Lambda(FunctionEndpoint<'a>),
}

impl Endpoint<'_> {
    pub(super) fn add<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        let (protocol, value) = match self {
            Self::Http(url) => {
                check_http(url)?;
                ("http", *url)
            }
            Self::Queue(arn) => {
                fields.scope.check(arn.scope())?;
                ("sqs", arn.as_str())
            }
            Self::Lambda(endpoint) => {
                fields.scope.check(endpoint.scope)?;
                ("lambda", endpoint.url)
            }
        };
        fields.add("Protocol", protocol)?;
        fields.add("Endpoint", value)
    }
}

/// A checked listing value, not authorization to create a subscription.
#[derive(Debug)]
pub enum ObservedEndpoint {
    /// HTTP callback.
    Http(Protected),
    /// Scoped SQS queue.
    Queue(QueueArn),
    /// Regional function URL. This is not a caller attestation.
    Lambda(Protected),
}

impl ObservedEndpoint {
    pub(super) fn read(scope: Scope, node: Node<'_, '_>) -> Result<Self, Error> {
        let protocol = required(node, "Protocol", 16)?;
        let value = required(node, "Endpoint", ENDPOINT_BYTES)?;
        match protocol.raw() {
            "http" => {
                check_http(value.raw())?;
                Ok(Self::Http(value))
            }
            "sqs" => Ok(Self::Queue(QueueArn::parse(scope, value.raw())?)),
            "lambda" => {
                check_function(scope, value.raw())?;
                Ok(Self::Lambda(value))
            }
            _ => Err(Error::Unsupported),
        }
    }
}

fn check_function(scope: Scope, url: &str) -> Result<(), Error> {
    if url.len() > ENDPOINT_BYTES {
        return Err(Error::Limit);
    }
    let raw = url.strip_prefix("https://").ok_or(Error::Scope)?;
    let host = raw.strip_suffix('/').unwrap_or(raw);
    EndpointIdentity::new(EndpointScheme::Https, host, 443, "/").map_err(|_| Error::Scope)?;
    let label = host
        .strip_suffix(".scw.cloud")
        .and_then(|s| s.strip_suffix(scope.region().name()))
        .and_then(|s| s.strip_suffix(".functions.fnc."))
        .ok_or(Error::Scope)?;
    if label.contains('.') || !label.contains('-') {
        return Err(Error::Scope);
    }
    Ok(())
}

fn check_http(url: &str) -> Result<(), Error> {
    if url.len() > ENDPOINT_BYTES {
        return Err(Error::Limit);
    }
    let raw = url.strip_prefix("http://").ok_or(Error::Invalid)?;
    let (base, query) = raw.split_once('?').unwrap_or((raw, ""));
    let (authority, path) = base.split_at(base.find('/').unwrap_or(base.len()));
    let (host, port) = match authority.split_once(':') {
        Some((host, digits))
            if !digits.starts_with('0') && digits.bytes().all(|b| b.is_ascii_digit()) =>
        {
            (host, digits.parse::<u16>().map_err(|_| Error::Invalid)?)
        }
        Some(_) => return Err(Error::Invalid),
        None => (authority, 80),
    };
    let path = path.strip_suffix('/').unwrap_or(path);
    let path = if path.is_empty() { "/" } else { path };
    EndpointIdentity::new(EndpointScheme::Http, host, port, path).map_err(|_| Error::Invalid)?;
    let (_, suffix) = host.rsplit_once('.').ok_or(Error::Invalid)?;
    if suffix.len() < 2
        || !suffix.bytes().all(|b| b.is_ascii_lowercase())
        || matches!(suffix, "localhost" | "local" | "internal")
        || base.contains("//")
        || !path.bytes().all(uri_byte)
        || !query.bytes().all(uri_byte)
    {
        return Err(Error::Invalid);
    }
    Ok(())
}

fn uri_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/?".contains(&byte)
}
