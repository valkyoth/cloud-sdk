//! Object data, versions, conditions, paging, forms and transactional transfers.

mod batch;
mod form;
mod list;
pub(super) mod mutate;
mod read;
pub(super) mod write;

pub use batch::{BatchResult, Deletion, Outcome};
pub use form::{Form, Preflight, PreflightResult};
pub(super) use list::KeyMarker;
pub use list::{Listing, ObjectEntry, ObjectPage, Page, Resume};
pub use mutate::{Delete, Deleted, Restore};
pub use read::{Downloaded, Metadata, Range, Read};
pub use write::{Copied, CopyObject, Properties, Source, StorageClass, Upload, Written};

use super::{
    Action, Checksum, Error, Intent, ObjectKey, Request, Result, Storage, Text,
    build::{DELETED, OK},
    request::{Check, Data},
    response::header,
    text::{Build, bounded},
    xml,
};
use core::fmt::{self, Write};

/// An exact opaque version, including the literal "null" version.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Version<'a>(&'a str);

impl<'a> Version<'a> {
    /// Reject controls, URL fragments and unrepresentable bytes.
    pub fn new(value: &'a str) -> Result<Self> {
        bounded(value, 1024)?;
        if value.contains(['#', '\\']) {
            return Err(Error::Input);
        }
        Ok(Self(value))
    }
    /// Unescaped version token.
    #[must_use]
    pub const fn as_str(self) -> &'a str {
        self.0
    }
}

impl fmt::Debug for Version<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Version([redacted])")
    }
}

/// One exact key and optional version selector.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Object<'a> {
    /// Bound to a single bucket by the client.
    pub key: ObjectKey<'a>,
    /// None selects the current version; it is not the literal null version.
    pub version: Option<Version<'a>>,
}

impl<'a> Object<'a> {
    /// Construct a current-version identity.
    pub fn current(key: &'a str) -> Result<Self> {
        Ok(Self {
            key: ObjectKey::new(key)?,
            version: None,
        })
    }

    /// Select a specific version.
    pub fn at(self, version: &'a str) -> Result<Self> {
        Ok(Self {
            version: Some(Version::new(version)?),
            ..self
        })
    }
}

/// Single strong entity tag. Never interpreted as a content digest.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct ETag<'a>(&'a str);

impl<'a> ETag<'a> {
    /// Accept quoted or bare service tags; no lists, weak validators or wildcard.
    pub fn new(value: &'a str) -> Result<Self> {
        let v = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(value);
        if v.is_empty()
            || v.len() > 256
            || !v.bytes().all(|b| {
                b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'+' | b'=' | b'/')
            })
        {
            return Err(Error::Input);
        }
        Ok(Self(v))
    }
    /// Exact unquoted token.
    #[must_use]
    pub const fn as_str(self) -> &'a str {
        self.0
    }

    pub(super) fn quoted(self) -> Result<Text> {
        let mut b = Build::new(258);
        write!(b, "\"{}\"", self.0)?;
        Ok(b.0)
    }
}

impl fmt::Debug for ETag<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ETag([redacted])")
    }
}

/// Write preconditions. No implicit unconditional overwrite.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WriteCondition<'a> {
    /// If-None-Match: *.
    #[default]
    CreateOnly,
    /// If-Match with one expected ETag.
    Match(ETag<'a>),
    /// Explicit unguarded overwrite. Requires destructive intent.
    Overwrite,
}

impl WriteCondition<'_> {
    pub(in crate::storage) fn apply(self, data: &mut Data<'_>) -> Result<()> {
        match self {
            Self::CreateOnly => data.header("if-none-match", "*"),
            Self::Match(etag) => data.header("if-match", etag.quoted()?.as_str()),
            Self::Overwrite => {
                data.intent = Intent::Destroy;
                Ok(())
            }
        }
    }
}

/// Read or copy-source precondition. Dates must be IMF-fixdate values.
#[derive(Clone, Copy)]
pub enum Condition<'a> {
    /// Exact strong validator.
    Match(ETag<'a>),
    /// Exclude one validator.
    NotMatch(ETag<'a>),
    /// Require newer content.
    ModifiedSince(&'a str),
    /// Require content unmodified since the specified time.
    UnmodifiedSince(&'a str),
}

pub(super) fn date(value: &str) -> Result<i64> {
    use cloud_sdk::rate_limit::{RetryAfter, WallClockTimestamp};
    if value.len() != 29 || !value.ends_with(" GMT") {
        return Err(Error::Input);
    }
    match RetryAfter::parse(value.as_bytes(), WallClockTimestamp::new(0)) {
        Ok(RetryAfter::HttpDate(date)) => Ok(date.epoch_seconds()),
        _ => Err(Error::Input),
    }
}

impl Condition<'_> {
    fn apply(self, data: &mut Data<'_>, source: bool) -> Result<()> {
        let mut name = Build::new(64);
        if source {
            name.write_str("x-amz-copy-source-")?;
        }
        let (key, value) = match self {
            Self::Match(e) => ("if-match", e.quoted()?),
            Self::NotMatch(e) => ("if-none-match", e.quoted()?),
            Self::ModifiedSince(d) => {
                date(d)?;
                ("if-modified-since", Text::copy(d)?)
            }
            Self::UnmodifiedSince(d) => {
                date(d)?;
                ("if-unmodified-since", Text::copy(d)?)
            }
        };
        name.write_str(key)?;
        data.header(name.0.as_str(), value.as_str())
    }
}

impl<'a> Storage<'a> {
    pub(super) fn object(
        self,
        action: Action,
        intent: Intent,
        object: Object<'a>,
        statuses: &'static [cloud_sdk::transport::StatusCode],
        limit: usize,
    ) -> Result<Data<'a>> {
        let mut data = self.plan(action, intent, Some(object.key), statuses, limit)?;
        data.retain(&["x-amz-version-id"])?;
        if let Some(v) = object.version {
            data.query("versionId", v.as_str())?;
            data.version = Some(v);
        }
        Ok(data)
    }
}
