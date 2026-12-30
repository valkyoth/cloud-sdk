use super::*;
use crate::storage::Bytes;
use crate::storage::response::Response;
use cloud_sdk::transport::{MAX_RAW_RESPONSE_BODY_BYTES, MediaType, StatusCode};

const PARTIAL: StatusCode = match StatusCode::new(206) {
    Some(v) => v,
    None => unreachable!(),
};
const INFO: &[&str] = &[
    "etag",
    "last-modified",
    "content-length",
    "content-range",
    "accept-ranges",
    "versionid",
    "x-amz-checksum-sha256",
    "x-amz-checksum-type",
    "x-amz-storage-class",
    "x-amz-restore",
    "x-amz-delete-marker",
    "x-amz-server-side-encryption",
    "x-amz-server-side-encryption-aws-kms-key-id",
    "x-amz-object-lock-mode",
    "x-amz-object-lock-retain-until-date",
    "x-amz-object-lock-legal-hold",
    "cache-control",
    "content-disposition",
    "content-encoding",
    "content-language",
    "expires",
];

/// Exact inclusive byte range. No automatic shortening or multipart/byteranges.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Range {
    /// Zero-based first offset.
    pub first: u64,
    /// Inclusive final offset.
    pub last: u64,
}

impl Range {
    /// Check ordering and return the exact length.
    pub fn length(self) -> Result<u64> {
        self.last
            .checked_sub(self.first)
            .and_then(|n| n.checked_add(1))
            .ok_or(Error::Input)
    }

    pub(in crate::storage) fn encode(self) -> Result<Text> {
        self.length()?;
        let mut b = Build::new(64);
        write!(b, "bytes={}-{}", self.first, self.last)?;
        Ok(b.0)
    }
}

/// Additional read constraints. The default admits only application/octet-stream.
#[derive(Clone, Copy, Default)]
pub struct Read<'a> {
    /// Exact single range. GET requires 206; HEAD accepts 200 or 206.
    pub range: Option<Range>,
    /// Optional strong validator or HTTP-date precondition.
    pub condition: Option<Condition<'a>>,
    /// Optional independently known SHA-256 of exactly the requested bytes.
    pub expected: Option<&'a Checksum>,
    /// Expected complete object size, not the range size.
    pub total: Option<u64>,
    /// Require and verify a full-object SHA-256 response.
    pub checksum_mode: bool,
    /// Up to eight media-type essences, without parameters.
    pub media: &'a [&'a str],
    /// Explicit lowercase x-amz-meta-* response headers to retain.
    pub metadata: &'a [&'a str],
}

/// Checked identity and framing. Additional admitted headers are on the reply.
#[derive(Debug)]
pub struct Metadata {
    /// Strong, unquoted entity tag.
    pub etag: Text,
    /// Returned object version, when available.
    pub version: Option<Text>,
    /// Size of the selected bytes.
    pub length: u64,
    /// Size of the entire object.
    pub total: u64,
    /// Exact validated selection, or None for a whole object.
    pub range: Option<Range>,
    /// Server SHA-256, if present. HEAD cannot verify the body.
    pub checksum: Option<Checksum>,
}

/// Bounded bytes, released only after all selected checks.
#[derive(Debug)]
pub struct Downloaded {
    /// Confirmed headers and byte selection.
    pub metadata: Metadata,
    /// SHA-256 of the returned bytes.
    pub digest: Checksum,
    pub(in crate::storage) bytes: Bytes,
}

impl Downloaded {
    /// Exact stored representation. No automatic text decoding or decompression.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.bytes.as_bytes()
    }
}

impl<'a> Storage<'a> {
    fn reading(
        self,
        action: Action,
        object: Object<'a>,
        read: Read<'a>,
        limit: usize,
    ) -> Result<Data<'a>> {
        if limit > MAX_RAW_RESPONSE_BODY_BYTES || read.media.len() > 8 || read.metadata.len() > 8 {
            return Err(Error::Limit);
        }
        if action == Action::GetObject
            && let Some(bytes) = read.range.map(Range::length).transpose()?.or(read.total)
            && bytes > u64::try_from(limit).map_err(|_| Error::Limit)?
        {
            return Err(Error::Input);
        }
        let statuses = match (read.range.is_some(), action) {
            (true, Action::HeadObject) => &[PARTIAL, StatusCode::OK][..],
            (true, _) => &[PARTIAL][..],
            _ => OK,
        };
        let mut d = self.object(action, Intent::Read, object, statuses, limit)?;
        d.retain(INFO)?;
        d.rules.media.clear();
        let media = if read.media.is_empty() {
            &["application/octet-stream"][..]
        } else {
            read.media
        };
        d.rules.media.try_reserve(media.len())?;
        for m in media {
            d.rules
                .media
                .push(MediaType::new(m).map_err(|_| Error::Input)?);
        }
        for name in read.metadata {
            meta_name(name)?;
        }
        d.retain(read.metadata)?;
        if let Some(range) = read.range {
            if read.checksum_mode || read.total.is_some_and(|size| range.last >= size) {
                return Err(Error::Input);
            }
            d.header("range", range.encode()?.as_str())?;
        }
        if let Some(condition) = read.condition {
            condition.apply(&mut d, false)?;
        }
        if read.checksum_mode {
            d.header("x-amz-checksum-mode", "ENABLED")?;
        }
        d.check = Check::Read(read);
        Ok(d)
    }

    /// Bounded GET of one object or exact range. Supply a per-response byte ceiling.
    pub fn get_object(
        self,
        object: Object<'a>,
        read: Read<'a>,
        max_bytes: usize,
    ) -> Result<Request<'a, Downloaded>> {
        self.reading(Action::GetObject, object, read, max_bytes)?
            .finish(|data, r| {
                let Check::Read(spec) = data.check else {
                    return Err(Error::Scope);
                };
                let meta = metadata(data, r)?;
                if usize::try_from(meta.length) != Ok(r.body().len()) {
                    return Err(Error::Integrity);
                }
                let digest = Checksum::of(r.body());
                if spec.expected.is_some_and(|v| v != &digest)
                    || meta.checksum.as_ref().is_some_and(|v| v != &digest)
                {
                    return Err(Error::Integrity);
                }
                let mut bytes = Bytes::zeroed(r.body().len())?;
                bytes.0.copy_from_slice(r.body());
                Ok(Downloaded {
                    metadata: meta,
                    digest,
                    bytes,
                })
            })
    }

    /// Fetch metadata only. An expected checksum requires a server checksum.
    pub fn head_object(
        self,
        object: Object<'a>,
        mut read: Read<'a>,
    ) -> Result<Request<'a, Metadata>> {
        if read.expected.is_some() {
            read.checksum_mode = true;
        }
        self.reading(Action::HeadObject, object, read, 0)?
            .finish(metadata)
    }
}

pub(super) fn meta_name(name: &str) -> Result<()> {
    let suffix = name.strip_prefix("x-amz-meta-").ok_or(Error::Input)?;
    if suffix.is_empty()
        || !suffix
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(Error::Input);
    }
    Ok(())
}

pub(super) fn decimal(v: &str) -> Result<u64> {
    if !v.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Response);
    }
    v.parse().map_err(|_| Error::Response)
}

pub(super) fn etag(r: &Response<'_>) -> Result<Text> {
    let value = header(r, "etag")?.ok_or(Error::Response)?;
    Text::copy(ETag::new(value).map_err(|_| Error::Response)?.as_str())
}

fn metadata(data: &Data<'_>, r: &Response<'_>) -> Result<Metadata> {
    let Check::Read(spec) = data.check else {
        return Err(Error::Scope);
    };
    let etag = etag(r)?;
    let length = decimal(header(r, "content-length")?.ok_or(Error::Response)?)?;
    let total = match (spec.range, header(r, "content-range")?) {
        (None, None) => length,
        (Some(range), Some(value)) => {
            let (span, total) = value
                .strip_prefix("bytes ")
                .and_then(|v| v.split_once('/'))
                .ok_or(Error::Response)?;
            let (first, last) = span.split_once('-').ok_or(Error::Response)?;
            let total = decimal(total)?;
            if decimal(first)? != range.first
                || decimal(last)? != range.last
                || total <= range.last
                || range.length()? != length
            {
                return Err(Error::Integrity);
            }
            total
        }
        _ => return Err(Error::Integrity),
    };
    if spec.total.is_some_and(|size| size != total)
        || header(r, "x-amz-delete-marker")?.is_some_and(|v| v != "false")
    {
        return Err(Error::Integrity);
    }
    let version = header(r, "x-amz-version-id")?
        .or(header(r, "versionid")?)
        .map(Text::copy)
        .transpose()?;
    let checksum = header(r, "x-amz-checksum-sha256")?
        .map(Checksum::from_base64)
        .transpose()?;
    if (spec.checksum_mode && checksum.is_none())
        || (spec.range.is_some() && checksum.is_some())
        || header(r, "x-amz-checksum-type")?
            .is_some_and(|v| v != "FULL_OBJECT" || checksum.is_none())
        || data.action == Action::HeadObject
            && spec.expected.is_some_and(|v| Some(v) != checksum.as_ref())
    {
        return Err(Error::Integrity);
    }
    let modified = header(r, "last-modified")?
        .map(date)
        .transpose()
        .map_err(|_| Error::Response)?;
    let valid = match spec.condition {
        Some(Condition::Match(e)) => e.as_str() == etag.as_str(),
        Some(Condition::NotMatch(e)) => e.as_str() != etag.as_str(),
        Some(Condition::ModifiedSince(d)) => modified.ok_or(Error::Response)? > date(d)?,
        Some(Condition::UnmodifiedSince(d)) => modified.ok_or(Error::Response)? <= date(d)?,
        None => true,
    };
    if !valid {
        return Err(Error::Integrity);
    }
    Ok(Metadata {
        etag,
        length,
        total,
        range: spec.range,
        version,
        checksum,
    })
}
