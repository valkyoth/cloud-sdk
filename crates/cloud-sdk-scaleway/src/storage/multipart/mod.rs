//! Caller-owned S3 multipart sessions. No automatic retries, cleanup or
//! unsupported ListParts requests. Persist authenticated state between steps.

mod checkpoint;
mod finish;
mod list;
mod part;
mod session;

pub use checkpoint::Resume;
pub use finish::{Completed, Terminal};
pub use list::{ListingResult, UploadInfo, UploadPage};
pub use part::{Part, Receipt};
pub use session::{Initiate, Session, State};

use super::{
    Action, Checksum, Error, Intent, ObjectKey, Request, Result, Storage, Text,
    build::{DELETED, OK},
    document::Document,
    object::{self, Range},
    request::{Check, Data},
    response::header,
    text::{Build, bounded, reserve},
    xml,
};
use crate::wire::xml::{Field as F, Occurs};
use alloc::vec::Vec;
use core::fmt::Write;

/// Scaleway upper bound, not AWS's larger part count.
pub const MAX_PARTS: u16 = 1000;
/// Conservative decimal part minimum, except for the last part.
pub const MIN_PART_BYTES: u64 = 5_000_000;
/// Maximum single upload part.
pub const MAX_PART_BYTES: u64 = 5_000_000_000;
/// Maximum assembled size.
pub const MAX_OBJECT_BYTES: u64 = 5_000_000_000_000;

/// Multipart checksum policy fixed at initiation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Checksums {
    /// Content-MD5 and SigV4 on directly uploaded bytes, ETag receipts for copy.
    ContentMd5,
    /// Also require SHA-256 per part and verify a composite SHA-256 on completion.
    CompositeSha256,
}

/// Exact positive length and fixed part geometry, including the final remainder.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Plan {
    length: u64,
    size: u64,
    count: u16,
    checksums: Checksums,
}

impl Plan {
    /// Reject unrepresentable schedules before creating any billed upload.
    pub fn new(length: u64, part_size: u64, checksums: Checksums) -> Result<Self> {
        if !(1..=MAX_OBJECT_BYTES).contains(&length)
            || !(MIN_PART_BYTES..=MAX_PART_BYTES).contains(&part_size)
        {
            return Err(Error::Limit);
        }
        let count = u16::try_from(length.div_ceil(part_size)).map_err(|_| Error::Limit)?;
        if count > MAX_PARTS {
            return Err(Error::Limit);
        }
        Ok(Self {
            length,
            size: part_size,
            count,
            checksums,
        })
    }

    /// Exact object size in bytes.
    #[must_use]
    pub const fn length(self) -> u64 {
        self.length
    }

    /// Configured non-final part size.
    #[must_use]
    pub const fn part_size(self) -> u64 {
        self.size
    }

    /// Required number of contiguous receipts.
    #[must_use]
    pub const fn count(self) -> u16 {
        self.count
    }

    /// Negotiated verification profile.
    #[must_use]
    pub const fn checksums(self) -> Checksums {
        self.checksums
    }

    /// Exact inclusive offsets for the given one-based part.
    pub fn range(self, number: u16) -> Result<Range> {
        if !(1..=self.count).contains(&number) {
            return Err(Error::Input);
        }
        let first = u64::from(number.saturating_sub(1))
            .checked_mul(self.size)
            .ok_or(Error::Limit)?;
        Ok(Range {
            first,
            last: first
                .saturating_add(self.size)
                .min(self.length)
                .saturating_sub(1),
        })
    }
}

fn upload_id(value: &str) -> Result<()> {
    bounded(value, 1024)?;
    if !value.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_' | b'.' | b'~')
    }) {
        return Err(Error::Input);
    }
    Ok(())
}

fn identity(data: &Data<'_>, root: xml::Node<'_, '_>) -> Result<()> {
    if xml::required(root, "Key")?.as_str() != data.key.ok_or(Error::Scope)?.as_str()
        || xml::required(root, "Bucket")?.as_str()
            != data.client.bucket().ok_or(Error::Scope)?.as_str()
    {
        return Err(Error::Scope);
    }
    Ok(())
}
