//! Deterministic AWS Query POST bodies. The operation must allowlist the action
//! and named fields, select the service, and sign the exact returned bytes.
//!
//! ```
//! use cloud_sdk_scaleway::wire::aws_query::{Query, Service};
//!
//! let query = Query::new(Service::Sqs, "SendMessage", &[("MessageBody", "a + b")], 512)?;
//! let mut storage = [0; 512];
//! let body = query.encode(&mut storage)?;
//! assert_eq!(body.as_str()?, "Action=SendMessage&Version=2012-11-05&MessageBody=a%20%2B%20b");
//! # Ok::<(), cloud_sdk_scaleway::wire::CodecError>(())
//! ```

use super::{CodecError, Encoded};
use cloud_sdk::buffer::{SnapshotEncoder, measure_snapshot_bounded};
use core::fmt;

/// HTTP media type for an AWS Query POST.
pub const CONTENT_TYPE: &str = "application/x-www-form-urlencoded";

/// Version bindings for the messaging query protocols.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Service {
    /// Queue actions.
    Sqs,
    /// Topic actions.
    Sns,
}

impl Service {
    /// The API version carried by the required Version parameter.
    #[must_use]
    pub const fn version(self) -> &'static str {
        match self {
            Self::Sqs => "2012-11-05",
            Self::Sns => "2010-03-31",
        }
    }
}

/// A checked, immutable AWS Query request snapshot.
#[derive(Clone, Copy)]
pub struct Query<'a> {
    service: Service,
    action: &'a str,
    fields: &'a [(&'a str, &'a str)],
    len: usize,
}

impl<'a> Query<'a> {
    /// Preflight the complete body, including Action and Version, under a byte
    /// cap. Pass raw values and strictly increasing, unique field names in
    /// ASCII order. List indices are positive decimals, without leading zeros.
    pub fn new(
        service: Service,
        action: &'a str,
        fields: &'a [(&'a str, &'a str)],
        max_bytes: usize,
    ) -> Result<Self, CodecError> {
        let cap = max_bytes.min(cloud_sdk::operation::LARGE_BODY_BYTES);
        if action.len() > 128 || fields.len() > 4096 {
            return Err(CodecError::Limit);
        }
        if !identifier(action) {
            return Err(CodecError::InvalidQuery);
        }
        let mut previous = "";
        for &(name, value) in fields {
            if name.len() > 256 || value.len() > cap {
                return Err(CodecError::Limit);
            }
            if !valid_name(name) {
                return Err(CodecError::InvalidQuery);
            }
            if name <= previous {
                return Err(CodecError::Duplicate);
            }
            previous = name;
        }
        let mut query = Self {
            service,
            action,
            fields,
            len: 0,
        };
        query.len = measure_snapshot_bounded(query, cap, CodecError::Limit, encode)?;
        Ok(query)
    }

    /// Exact Content-Length of this body.
    #[must_use]
    pub const fn encoded_len(self) -> usize {
        self.len
    }

    /// Write RFC 3986 components, not HTML form-style plus signs for spaces.
    pub fn encode(self, output: &mut [u8]) -> Result<Encoded<'_>, CodecError> {
        Encoded::write(self, output, self.len, encode)
    }
}

impl fmt::Debug for Query<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Query([redacted])")
    }
}

fn identifier(value: &str) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn valid_name(name: &str) -> bool {
    let mut segments = name.split('.');
    let Some(root) = segments.next() else {
        return false;
    };
    identifier(root)
        && !root.eq_ignore_ascii_case("Action")
        && !root.eq_ignore_ascii_case("Version")
        && segments.all(|part| {
            identifier(part)
                || (!part.starts_with('0')
                    && part.bytes().all(|b| b.is_ascii_digit())
                    && part.parse::<u32>().is_ok())
        })
}

fn encode(
    query: Query<'_>,
    writer: &mut SnapshotEncoder<'_, CodecError>,
) -> Result<(), CodecError> {
    let mut first = true;
    writer.query_pair(&mut first, "Action", query.action)?;
    writer.query_pair(&mut first, "Version", query.service.version())?;
    for &(key, value) in query.fields {
        writer.query_pair(&mut first, key, value)?;
    }
    Ok(())
}
