use alloc::{string::String, vec::Vec};
use core::fmt;

use cloud_sdk::transport::MediaType;
use cloud_sdk_sanitization::sanitize_bytes;

use super::{Blob, Digest, Error, json};

/// Maximum admitted serialized manifest or image index, including whitespace.
pub const MAX_MANIFEST_BYTES: usize = 4 * 1024 * 1024;
/// Aggregate descriptor limit, including config and subject.
pub const MAX_DESCRIPTORS: usize = 1024;

pub(super) const ACCEPT: &str = concat!(
    "application/vnd.oci.image.manifest.v1+json, ",
    "application/vnd.oci.image.index.v1+json, ",
    "application/vnd.docker.distribution.manifest.v2+json, ",
    "application/vnd.docker.distribution.manifest.list.v2+json"
);

/// Negotiated schema-2 image manifest or multi-platform index.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManifestType {
    /// OCI image manifest.
    Oci,
    /// OCI image index.
    OciIndex,
    /// Docker schema-2 image manifest.
    Docker,
    /// Docker schema-2 manifest list.
    DockerList,
}

impl ManifestType {
    /// Returns the canonical HTTP media type.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Oci => "application/vnd.oci.image.manifest.v1+json",
            Self::OciIndex => "application/vnd.oci.image.index.v1+json",
            Self::Docker => "application/vnd.docker.distribution.manifest.v2+json",
            Self::DockerList => "application/vnd.docker.distribution.manifest.list.v2+json",
        }
    }

    /// Whether this document contains child manifests instead of image layers.
    #[must_use]
    pub const fn is_index(self) -> bool {
        matches!(self, Self::OciIndex | Self::DockerList)
    }

    pub(super) fn from_essence(value: &str) -> Result<Self, Error> {
        [Self::Oci, Self::OciIndex, Self::Docker, Self::DockerList]
            .into_iter()
            .find(|kind| kind.as_str().eq_ignore_ascii_case(value))
            .ok_or(Error::Media)
    }
}

/// Location of a descriptor in a manifest.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DescriptorRole {
    /// Image configuration.
    Config,
    /// One layer, in source order.
    Layer,
    /// An image index entry.
    Child,
    /// Related object; no referrers API is inferred.
    Subject,
}

/// Descriptor content, never a request to fetch an external URL.
pub struct Descriptor {
    /// Where this descriptor appeared.
    pub role: DescriptorRole,
    /// Exact digest and size of the referenced representation.
    pub content: Blob,
    media: String,
    /// One or more alternate URLs were advertised. These are never resolved.
    pub has_urls: bool,
    platform: Option<Platform>,
}

impl Descriptor {
    /// Returns the descriptor media type without interpreting its payload.
    #[must_use]
    pub fn media_type(&self) -> &str {
        &self.media
    }

    /// Declared index-entry platform, if present.
    #[must_use]
    pub const fn platform(&self) -> Option<&Platform> {
        self.platform.as_ref()
    }
}

impl fmt::Debug for Descriptor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Descriptor")
            .field("role", &self.role)
            .field("size", &self.content.size)
            .field("has_urls", &self.has_urls)
            .finish_non_exhaustive()
    }
}

/// Index entry platform. Extra OS fields remain in the original document.
#[derive(Default)]
pub struct Platform {
    pub(super) architecture: String,
    pub(super) os: String,
    pub(super) variant: Option<String>,
}

impl Platform {
    /// Declared CPU architecture.
    #[must_use]
    pub fn architecture(&self) -> &str {
        &self.architecture
    }

    /// Declared OS.
    #[must_use]
    pub fn os(&self) -> &str {
        &self.os
    }

    /// Optional CPU variant.
    #[must_use]
    pub fn variant(&self) -> Option<&str> {
        self.variant.as_deref()
    }
}

#[derive(Default)]
pub(super) struct PendingDescriptor {
    pub digest: Option<Digest>,
    pub size: Option<u64>,
    pub media: Option<String>,
    pub urls: bool,
    pub platform: Option<Platform>,
}

impl PendingDescriptor {
    pub fn finish(self, role: DescriptorRole) -> Result<Descriptor, Error> {
        let media = self.media.ok_or(Error::Manifest)?;
        MediaType::new(&media).map_err(|_| Error::Media)?;
        if let Some(ref platform) = self.platform
            && (platform.architecture.is_empty() || platform.os.is_empty())
        {
            return Err(Error::Manifest);
        }
        Ok(Descriptor {
            role,
            content: Blob {
                digest: self.digest.ok_or(Error::Manifest)?,
                size: self.size.ok_or(Error::Manifest)?,
            },
            media,
            has_urls: self.urls,
            platform: self.platform,
        })
    }
}

/// A checked manifest or index. Encoding never reorders keys, normalizes
/// whitespace or changes extensions. The retained wire bytes are wiped on drop.
pub struct Manifest {
    kind: ManifestType,
    content: Blob,
    bytes: Vec<u8>,
    descriptors: Vec<Descriptor>,
}

impl Manifest {
    /// Validates and retains the exact caller-provided representation.
    pub fn parse(kind: ManifestType, bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(Error::Limit);
        }
        let descriptors = json::manifest(kind, bytes)?;
        let content = Blob::of(bytes)?;
        let mut wire = Vec::new();
        wire.try_reserve_exact(bytes.len())
            .map_err(|_| Error::Limit)?;
        wire.extend_from_slice(bytes);
        Ok(Self {
            kind,
            content,
            bytes: wire,
            descriptors,
        })
    }

    /// Exact validated bytes, which may contain sensitive application metadata.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Media type used to parse or publish this representation.
    #[must_use]
    pub const fn kind(&self) -> ManifestType {
        self.kind
    }

    /// Digest and byte length of the original document.
    #[must_use]
    pub const fn content(&self) -> Blob {
        self.content
    }

    /// All descriptors in document order. No dependency is implicitly retrieved.
    #[must_use]
    pub fn descriptors(&self) -> &[Descriptor] {
        &self.descriptors
    }
}

impl Drop for Manifest {
    fn drop(&mut self) {
        sanitize_bytes(&mut self.bytes);
    }
}

impl fmt::Debug for Manifest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Manifest")
            .field("kind", &self.kind)
            .field("size", &self.content.size)
            .field("descriptors", &self.descriptors.len())
            .finish_non_exhaustive()
    }
}
