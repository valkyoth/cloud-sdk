use super::*;
use crate::storage::response::Response;
use crate::{
    storage::{
        bucket::{Tag, tags},
        digest::content_md5,
    },
    wire::{scalar::Timestamp, xml::Field},
};
use cloud_sdk::transport::ContentType;

/// Object Storage classes. Unrecognized classes cannot be selected.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StorageClass {
    /// Standard Multi-AZ.
    #[default]
    Standard,
    /// Standard One Zone.
    OneZone,
    /// Archival storage.
    Glacier,
}

impl StorageClass {
    pub(in crate::storage) fn token(self) -> &'static str {
        match self {
            Self::Standard => "STANDARD",
            Self::OneZone => "ONEZONE_IA",
            Self::Glacier => "GLACIER",
        }
    }

    pub(in crate::storage) fn parse(value: &str) -> Result<Self> {
        match value {
            "STANDARD" => Ok(Self::Standard),
            "ONEZONE_IA" => Ok(Self::OneZone),
            "GLACIER" => Ok(Self::Glacier),
            _ => Err(Error::Response),
        }
    }
}

/// Content headers. Metadata names must be full lowercase x-amz-meta-* names;
/// other headers cannot be injected through this field.
#[derive(Clone, Copy, Default)]
pub struct Properties<'a> {
    /// Optional explicit server-managed encryption for this operation.
    pub encryption: Option<crate::storage::access::Encryption<'a>>,
    /// Complete Content-Type including any parameters.
    pub content_type: Option<&'a str>,
    /// Cache policy.
    pub cache_control: Option<&'a str>,
    /// Content disposition.
    pub disposition: Option<&'a str>,
    /// Representation encoding; aws-chunked is reserved for the signer.
    /// Use buffered PUT or set this at multipart initiation. Streaming a
    /// single PUT with this field set returns `Error::Unsupported`.
    pub encoding: Option<&'a str>,
    /// Representation language.
    pub language: Option<&'a str>,
    /// Absolute IMF-fixdate expiry.
    pub expires: Option<&'a str>,
    /// Up to eight distinct sensitive metadata fields.
    pub metadata: &'a [(&'a str, &'a str)],
}

impl Properties<'_> {
    pub(in crate::storage) fn apply(self, d: &mut Data<'_>) -> Result<()> {
        if let Some(encryption) = self.encryption {
            encryption.apply(d)?;
        }
        if self.metadata.len() > 8 {
            return Err(Error::Limit);
        }
        if let Some(t) = self.content_type {
            ContentType::new(t).map_err(|_| Error::Input)?;
        }
        if let Some(t) = self.expires {
            date(t)?;
        }
        if self.encoding.is_some_and(|s| {
            s.split(',')
                .any(|v| v.trim().eq_ignore_ascii_case("aws-chunked"))
        }) {
            return Err(Error::Input);
        }
        for (k, v) in [
            ("content-type", self.content_type),
            ("cache-control", self.cache_control),
            ("content-disposition", self.disposition),
            ("content-encoding", self.encoding),
            ("content-language", self.language),
            ("expires", self.expires),
        ] {
            if let Some(value) = v {
                bounded(value, 1024)?;
                d.header(k, value)?;
            }
        }
        for (name, value) in self.metadata {
            read::meta_name(name)?;
            d.header(name, value)?;
        }
        Ok(())
    }
}

/// PUT options. Defaults protect existing data and use Content-MD5 plus SigV4.
#[derive(Clone, Copy, Default)]
pub struct Upload<'a> {
    /// Destination precondition.
    pub condition: WriteCondition<'a>,
    /// Content and metadata headers.
    pub properties: Properties<'a>,
    /// Optional explicit storage class.
    pub class: Option<StorageClass>,
    /// Tags included in the same mutation.
    pub tags: &'a [Tag],
    /// Additionally send SHA-256 and require its exact response echo.
    pub sha256: bool,
}

/// Successful PUT or form upload, never inferred from an ETag alone.
#[derive(Debug)]
pub struct Written {
    /// Strong, unquoted entity tag.
    pub etag: Text,
    /// Version returned by the service.
    pub version: Option<Text>,
    /// Full SHA-256 if the service provided one.
    pub checksum: Option<Checksum>,
}

pub(in crate::storage) fn tagging(d: &mut Data<'_>, values: &[Tag]) -> Result<()> {
    tags::validate(values, 10)?;
    if values.is_empty() {
        return Ok(());
    }
    let mut field = Build::new(1024);
    for (i, t) in values.iter().enumerate() {
        if i != 0 {
            field.write_char('&')?;
        }
        field.component(t.key.as_str(), false)?;
        field.write_char('=')?;
        field.component(t.value.as_str(), false)?;
    }
    d.header("x-amz-tagging", field.0.as_str())
}

pub(in crate::storage) fn payload<'a>(
    d: &mut Data<'a>,
    bytes: &'a [u8],
    sha256: bool,
) -> Result<()> {
    d.payload = bytes;
    if !d
        .headers
        .iter()
        .any(|(name, _)| name.as_str() == "content-type")
    {
        d.header("content-type", "application/octet-stream")?;
    }
    d.header("content-md5", content_md5(bytes)?.as_str())?;
    if sha256 {
        d.header(
            "x-amz-checksum-sha256",
            Checksum::of(bytes).base64()?.as_str(),
        )?;
    }
    d.retain(&[
        "etag",
        "x-amz-checksum-sha256",
        "x-amz-checksum-type",
        "x-amz-server-side-encryption",
    ])?;
    Ok(())
}

pub(in crate::storage) fn written(d: &Data<'_>, r: &Response<'_>) -> Result<Written> {
    crate::wire::empty_response(r.body())?;
    let checksum = header(r, "x-amz-checksum-sha256")?
        .map(Checksum::from_base64)
        .transpose()?;
    if checksum
        .as_ref()
        .is_some_and(|c| *c != Checksum::of(d.payload))
        || checksum.is_none()
            && d.headers
                .iter()
                .any(|(n, _)| n.as_str() == "x-amz-checksum-sha256")
        || header(r, "x-amz-checksum-type")?
            .is_some_and(|v| v != "FULL_OBJECT" || checksum.is_none())
    {
        return Err(Error::Integrity);
    }
    Ok(Written {
        etag: read::etag(r)?,
        version: header(r, "x-amz-version-id")?.map(Text::copy).transpose()?,
        checksum,
    })
}

impl<'a> Storage<'a> {
    /// Prepare a PUT over immutable caller-owned bytes. Use the streaming
    /// executor above the ordinary buffered plan limit.
    pub fn put_object(
        self,
        key: ObjectKey<'a>,
        bytes: &'a [u8],
        options: Upload<'a>,
    ) -> Result<Request<'a, Written>> {
        if u64::try_from(bytes.len()).map_err(|_| Error::Limit)? > 5_000_000_000 {
            return Err(Error::Limit);
        }
        let mut d = self.plan(Action::PutObject, Intent::Write, Some(key), OK, 0)?;
        d.retain(&["x-amz-version-id"])?;
        options.condition.apply(&mut d)?;
        options.properties.apply(&mut d)?;
        if let Some(class) = options.class {
            d.header("x-amz-storage-class", class.token())?;
        }
        tagging(&mut d, options.tags)?;
        payload(&mut d, bytes, options.sha256)?;
        d.finish(written)
    }
}

/// A separately configured source, not a URL or raw copy-source header.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    /// Source bucket, independently bound to the same project and region.
    pub bucket: Storage<'a>,
    /// Source key and version.
    pub object: Object<'a>,
    /// Source-side conditional, separate from the destination precondition.
    /// Without an explicit version a strong If-Match is required.
    pub condition: Option<Condition<'a>>,
}

impl<'a> Source<'a> {
    pub(in crate::storage) fn apply(self, d: &mut Data<'a>) -> Result<()> {
        if self.bucket.project() != d.client.project() || self.bucket.region() != d.client.region()
        {
            return Err(Error::Scope);
        }
        let name = self.bucket.bucket().ok_or(Error::Scope)?;
        if self.object.version.is_none() && !matches!(self.condition, Some(Condition::Match(_))) {
            return Err(Error::Consent);
        }
        let mut path = Build::new(1024);
        write!(path, "/{}/", name.as_str())?;
        path.component(self.object.key.as_str(), true)?;
        if let Some(v) = self.object.version {
            path.write_str("?versionId=")?;
            path.component(v.as_str(), false)?;
        }
        d.header("x-amz-copy-source", path.0.as_str())?;
        if let Some(known) = self.bucket.owner {
            d.header("x-amz-source-expected-bucket-owner", known)?;
        }
        if let Some(c) = self.condition {
            c.apply(d, true)?;
        }
        d.retain(&["x-amz-copy-source-version-id"])?;
        d.check = Check::Copy(self.object.version);
        Ok(())
    }
}

/// Destination settings. None preserves source metadata/tags; Some replaces.
#[derive(Clone, Copy, Default)]
pub struct CopyObject<'a> {
    /// Conditional destination write.
    pub condition: WriteCondition<'a>,
    /// Explicit replacement metadata.
    pub replace: Option<Properties<'a>>,
    /// Explicit replacement tags, including an empty set to remove.
    pub tags: Option<&'a [Tag]>,
    /// Optional target storage class.
    pub class: Option<StorageClass>,
}

/// Checked copy result.
#[derive(Debug)]
pub struct Copied {
    /// New unquoted ETag.
    pub etag: Text,
    /// Confirmation time.
    pub modified: Timestamp,
    /// Reported copy checksum, if any. This is not a local download verification.
    pub checksum: Option<Checksum>,
}

pub(in crate::storage) fn copied(d: &Data<'_>, r: &Response<'_>) -> Result<Copied> {
    let Check::Copy(source) = d.check else {
        return Err(Error::Scope);
    };
    let returned = header(r, "x-amz-copy-source-version-id")?;
    if let Some(v) = source
        && Some(v.as_str()) != returned
    {
        return Err(Error::Scope);
    }
    if let Some(v) = returned {
        Version::new(v).map_err(|_| Error::Response)?;
    }
    let name = if d.action == Action::CopyObject {
        "CopyObjectResult"
    } else {
        "CopyPartResult"
    };
    xml::document(
        r.body(),
        Field::record(
            name,
            &[
                Field::text("ETag"),
                Field::text("LastModified"),
                xml::opt("ChecksumSHA256"),
            ],
        ),
        |root| {
            let etag = xml::required(root, "ETag")?;
            let etag = Text::copy(
                ETag::new(etag.as_str())
                    .map_err(|_| Error::Response)?
                    .as_str(),
            )?;
            Ok(Copied {
                etag,
                modified: Timestamp::parse(xml::required(root, "LastModified")?.as_str())?,
                checksum: xml::optional(root, "ChecksumSHA256")?
                    .map(|v| Checksum::from_base64(v.as_str()))
                    .transpose()?,
            })
        },
    )
}

impl<'a> Storage<'a> {
    /// Copy an independently pinned source. A 200 Error is not a successful copy.
    pub fn copy_object(
        self,
        key: ObjectKey<'a>,
        source: Source<'a>,
        options: CopyObject<'a>,
    ) -> Result<Request<'a, Copied>> {
        let mut d = self.plan(Action::CopyObject, Intent::Write, Some(key), OK, 16 * 1024)?;
        d.retain(&["x-amz-version-id", "x-amz-server-side-encryption"])?;
        source.apply(&mut d)?;
        options.condition.apply(&mut d)?;
        if let Some(props) = options.replace {
            d.header("x-amz-metadata-directive", "REPLACE")?;
            props.apply(&mut d)?;
        }
        if let Some(tags) = options.tags {
            d.header("x-amz-tagging-directive", "REPLACE")?;
            tagging(&mut d, tags)?;
        }
        if let Some(class) = options.class {
            d.header("x-amz-storage-class", class.token())?;
        }
        d.finish(copied)
    }
}
