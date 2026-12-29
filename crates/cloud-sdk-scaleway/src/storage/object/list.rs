use super::*;
use crate::{
    storage::{
        bucket::{Owner, discover},
        text::reserve,
    },
    wire::{
        scalar::{Timestamp, encode_u64},
        xml::{
            Field as F,
            Occurs::{Optional, Repeated},
        },
    },
};
use alloc::vec::Vec;
use xml::{Node, opt};
mod decode;
use decode::decode;

/// Shared, bounded listing filters. Keys are never interpreted as URLs.
#[derive(Clone, Copy, Default)]
pub struct Listing<'a> {
    /// Exact key prefix.
    pub prefix: Option<&'a str>,
    /// Optional common-prefix grouping delimiter.
    pub delimiter: Option<&'a str>,
    /// Page size, defaulting to 1000.
    pub max: Option<u16>,
}

/// Mutually exclusive pagination dialects.
#[derive(Clone, Copy)]
pub enum Page<'a> {
    /// Original marker-based API.
    V1 {
        /// Resume after this key.
        marker: Option<&'a str>,
    },
    /// Continuation-token based API.
    V2 {
        /// Opaque continuation token, distinct from a key.
        token: Option<&'a str>,
        /// Exclusive first-page lower bound, never combined with a token.
        start_after: Option<&'a str>,
        /// Request per-object owner records.
        fetch_owner: bool,
    },
    /// Ordered version and delete-marker listing.
    Versions {
        /// Exact key marker.
        key: Option<&'a str>,
        /// Optional version marker associated with the key.
        version: Option<Version<'a>>,
    },
}

pub(in crate::storage) struct KeyMarker<'a> {
    pub key: Option<&'a str>,
    pub id: Option<&'a str>,
}

impl KeyMarker<'_> {
    pub fn check(&self, key: &str, id: Option<&str>) -> Result<()> {
        // Only keys are ordered. Version and upload IDs are opaque positions
        // within one key; a key-only marker skips that entire key.
        if let Some(after) = self.key
            && (key < after || key == after && (self.id.is_none() || self.id == id))
        {
            return Err(Error::Response);
        }
        Ok(())
    }

    pub fn check_next<'a>(
        &self,
        key: &Text,
        id: Option<&Text>,
        mut returned: impl Iterator<Item = &'a Text>,
    ) -> Result<()> {
        bounded(key.as_str(), 1024).map_err(|_| Error::Response)?;
        self.check(key.as_str(), id.map(Text::as_str))?;
        if returned.any(|item| item.as_str() > key.as_str()) {
            return Err(Error::Response);
        }
        Ok(())
    }
}

impl<'a> Page<'a> {
    fn marker(self) -> KeyMarker<'a> {
        match self {
            Self::V1 { marker }
            | Self::V2 {
                start_after: marker,
                ..
            } => KeyMarker {
                key: marker,
                id: None,
            },
            Self::Versions { key, version } => KeyMarker {
                key,
                id: version.map(Version::as_str),
            },
        }
    }
}

/// Explicit continuation, not a URL and never followed automatically.
#[derive(Debug)]
pub enum Resume {
    /// V1 key marker.
    Marker(Text),
    /// V2 opaque token.
    Continuation(Text),
    /// Version listing cursor.
    Versions {
        /// Last key.
        key: Text,
        /// Associated version marker if present.
        version: Option<Text>,
    },
}

/// One object, version or delete marker. No invented metadata on markers.
#[derive(Debug)]
pub struct ObjectEntry {
    /// Raw object key, possibly outside the transport's representable subset.
    pub key: Text,
    /// Exact version for version listings.
    pub version: Option<Text>,
    /// Whether this version is latest.
    pub latest: Option<bool>,
    /// True for a versioned delete marker.
    pub deleted: bool,
    /// Returned modification timestamp.
    pub modified: Timestamp,
    /// Unquoted strong ETag, absent for markers.
    pub etag: Option<Text>,
    /// Size in bytes, absent for markers.
    pub size: Option<u64>,
    /// Storage class if known.
    pub class: Option<StorageClass>,
    /// Optional object owner; never assumed to be the bucket owner.
    pub owner: Option<Owner>,
    /// Observed checksum algorithm labels. These never choose a verifier.
    pub algorithms: Vec<Text>,
}

/// One checked page of object records.
#[derive(Debug)]
pub struct ObjectPage {
    /// Entries in service order, including interleaved delete markers.
    pub entries: Vec<ObjectEntry>,
    /// Grouped prefixes.
    pub prefixes: Vec<Text>,
    /// Required for truncated results, absent otherwise.
    pub next: Option<Resume>,
}

const FIELDS: &[F<'_>] = &[
    F::text("Key"),
    opt("VersionId"),
    opt("IsLatest"),
    F::text("LastModified"),
    opt("ETag"),
    opt("Size"),
    opt("StorageClass"),
    F::record("Owner", discover::OWNER).occurs(Optional),
    F::text("ChecksumAlgorithm").occurs(Repeated),
    opt("ChecksumType"),
];
const COMMON: F<'_> = F::record("CommonPrefixes", &[F::text("Prefix")]).occurs(Repeated);
const OBJECTS: F<'_> = F::record(
    "ListBucketResult",
    &[
        F::text("Name"),
        opt("Prefix"),
        opt("Delimiter"),
        F::text("MaxKeys"),
        F::text("IsTruncated"),
        opt("Marker"),
        opt("NextMarker"),
        opt("KeyCount"),
        opt("ContinuationToken"),
        opt("NextContinuationToken"),
        opt("StartAfter"),
        F::record("Contents", FIELDS).occurs(Repeated),
        COMMON,
    ],
);
const VERSIONS: F<'_> = F::record(
    "ListVersionsResult",
    &[
        F::text("Name"),
        opt("Prefix"),
        opt("Delimiter"),
        F::text("MaxKeys"),
        F::text("IsTruncated"),
        opt("KeyMarker"),
        opt("VersionIdMarker"),
        opt("NextKeyMarker"),
        opt("NextVersionIdMarker"),
        F::record("Version", FIELDS).occurs(Repeated),
        F::record("DeleteMarker", FIELDS).occurs(Repeated),
        COMMON,
    ],
);

fn bind_page(d: &mut Data<'_>, page: Page<'_>) -> Result<()> {
    match page {
        Page::V1 { marker } => {
            if let Some(v) = marker {
                bounded(v, 1024)?;
                d.query("marker", v)?;
            }
        }
        Page::V2 {
            token,
            start_after,
            fetch_owner,
        } => {
            if token.is_some() && start_after.is_some() {
                return Err(Error::Input);
            }
            for (name, value) in [("continuation-token", token), ("start-after", start_after)] {
                if let Some(v) = value {
                    bounded(v, 2048)?;
                    d.query(name, v)?;
                }
            }
            if fetch_owner {
                d.query("fetch-owner", "true")?;
            }
        }
        Page::Versions { key, version } => {
            if let Some(k) = key {
                bounded(k, 1024)?;
                d.query("key-marker", k)?;
            }
            if let Some(v) = version {
                if key.is_none() {
                    return Err(Error::Input);
                }
                d.query("version-id-marker", v.as_str())?;
            }
        }
    }
    Ok(())
}

impl Listing<'_> {
    pub(in crate::storage) fn prefixes(
        self,
        root: Node<'_, '_>,
        remaining: usize,
        marker: Option<&str>,
    ) -> Result<Vec<Text>> {
        xml::many(root, "CommonPrefixes", remaining, |n| {
            let prefix = xml::required(n, "Prefix")?;
            if !prefix.as_str().starts_with(self.prefix.unwrap_or_default())
                || !prefix
                    .as_str()
                    .ends_with(self.delimiter.ok_or(Error::Scope)?)
            {
                return Err(Error::Scope);
            }
            if marker.is_some_and(|after| prefix.as_str() <= after) {
                return Err(Error::Response);
            }
            Ok(prefix)
        })
    }

    pub(in crate::storage) fn apply(self, d: &mut Data<'_>, max_name: &'static str) -> Result<()> {
        if let Some(n) = self.max {
            if !(1..=1000).contains(&n) {
                return Err(Error::Limit);
            }
            d.query(max_name, encode_u64(u64::from(n))?.as_str())?;
        }
        for (name, value) in [("prefix", self.prefix), ("delimiter", self.delimiter)] {
            if let Some(v) = value {
                bounded(v, 1024)?;
                d.query(name, v)?;
            }
        }
        Ok(())
    }
}

impl<'a> Storage<'a> {
    /// List objects, V2 contents, or versions with a typed pagination dialect.
    pub fn list_objects(
        self,
        filter: Listing<'a>,
        page: Page<'a>,
    ) -> Result<Request<'a, ObjectPage>> {
        let action = match page {
            Page::V1 { .. } => Action::ListObjects,
            Page::V2 { .. } => Action::ListObjectsV2,
            Page::Versions { .. } => Action::ListObjectVersions,
        };
        let mut d = self.plan(action, Intent::Read, None, OK, xml::DOCUMENT_LIMIT)?;
        filter.apply(&mut d, "max-keys")?;
        bind_page(&mut d, page)?;
        d.check = Check::Page(filter, page);
        d.finish(|d, r| {
            let Check::Page(filter, page) = d.check else {
                return Err(Error::Scope);
            };
            let schema = if matches!(page, Page::Versions { .. }) {
                VERSIONS
            } else {
                OBJECTS
            };
            xml::document(r.body(), schema, |root| {
                decode(d.client, root, filter, page)
            })
        })
    }
}
