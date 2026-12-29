use super::VersionError;
use crate::{
    discovery::DiscoveryValue,
    identifiers::{CrateName, Version},
};
use alloc::vec::Vec;

/// Schema-checked version metadata, retaining nullable, archived and future fields.
/// License, links, publisher details and feature values are untrusted inert data.
#[derive(Debug)]
pub struct VersionRecord(pub(super) DiscoveryValue);
impl VersionRecord {
    /// Lends the registry's exact crate spelling and version, including build
    /// metadata, for a follow-up request. Neither borrow escapes the callback.
    pub fn with_identity<R>(
        &self,
        inspect: impl FnOnce(CrateName<'_>, Version<'_>) -> R,
    ) -> Result<R, VersionError> {
        self.0.required("crate")?.with_text(|name| {
            let name = CrateName::new(name).map_err(|_| VersionError::Value)?;
            self.0.required("num")?.with_text(|num| {
                let version = Version::new(num).map_err(|_| VersionError::Value)?;
                Ok(inspect(name, version))
            })?
        })?
    }
    /// Registry-reported archive length in bytes, not the extracted size.
    pub fn crate_size(&self) -> Result<u64, VersionError> {
        self.0.required("crate_size")?.count(i32::MAX as u64)
    }
    /// Registry SHA-256 in the byte order expected by
    /// [`ArtifactDownload`](crate::downloads::ArtifactDownload). This is
    /// metadata, not proof of the response origin or of archive integrity.
    pub fn checksum(&self) -> Result<[u8; 32], VersionError> {
        self.0.required("checksum")?.with_text(|hex| {
            let encoded: &[u8; 64] = hex.as_bytes().try_into().map_err(|_| VersionError::Value)?;
            let mut digest = [0; 32];
            for (byte, pair) in digest.iter_mut().zip(encoded.as_chunks::<2>().0) {
                let pair = core::str::from_utf8(pair).map_err(|_| VersionError::Value)?;
                *byte = u8::from_str_radix(pair, 16).map_err(|_| VersionError::Value)?;
            }
            Ok(digest)
        })?
    }
    /// Yank state at the time of this response, not an index freshness guarantee.
    pub fn yanked(&self) -> Result<bool, VersionError> {
        self.0.required("yanked")?.boolean()
    }
    /// Complete protected record; missing and explicit null remain distinguishable.
    pub const fn fields(&self) -> &DiscoveryValue {
        &self.0
    }
}
/// Version-list continuation is explicit; it never authorizes automatic crawling.
#[derive(Debug)]
pub enum VersionContinuation {
    /// No further provider link.
    End,
    /// Inert query link already checked against the original request.
    Next(crate::catalog::CatalogLink),
}
/// Bounded version list with the complete source metadata retained.
#[derive(Debug)]
pub struct VersionPage {
    /// Records bound to the requested crate and optional exact-version filter.
    pub versions: Vec<VersionRecord>,
    /// Source metadata, including optional release tracks.
    pub meta: DiscoveryValue,
    /// Explicit next step; no request is dispatched automatically.
    pub next: VersionContinuation,
}
/// Known kinds are typed; future spellings remain available in the record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DependencyKind {
    /// Normal dependency.
    Normal,
    /// Development dependency.
    Dev,
    /// Build dependency.
    Build,
    /// Unknown source spelling retained, not interpreted as normal.
    Unknown,
}
/// Bounded dependency metadata. Requirement strings are preserved, not resolved.
#[derive(Debug)]
pub struct DependencyRecord(pub(super) DiscoveryValue);
impl DependencyRecord {
    /// Complete protected record including exact requirement, features and target.
    pub const fn fields(&self) -> &DiscoveryValue {
        &self.0
    }
    /// Kind classification never coerces a future value to a known variant.
    pub fn kind(&self) -> Result<DependencyKind, VersionError> {
        self.0.required("kind")?.with_text(|s| match s {
            "normal" => DependencyKind::Normal,
            "dev" => DependencyKind::Dev,
            "build" => DependencyKind::Build,
            _ => DependencyKind::Unknown,
        })
    }
}
/// README URL metadata, never trusted/rendered HTML or a fetch capability.
#[derive(Debug)]
pub struct ReadmeLocation(pub(super) DiscoveryValue);
impl ReadmeLocation {
    /// Inspect the URL text without fetching or forwarding credentials to it.
    pub fn with_url<R>(&self, inspect: impl FnOnce(&str) -> R) -> Result<R, VersionError> {
        self.0.required("url")?.with_text(inspect)
    }
    /// Retains the complete bounded source object, including future fields.
    pub const fn fields(&self) -> &DiscoveryValue {
        &self.0
    }
}
/// Success selected by the exact immutable operation.
#[derive(Debug)]
pub enum VersionResponse {
    /// Version list with source metadata and bounded continuation.
    Versions(VersionPage),
    /// Exact version detail.
    Version(VersionRecord),
    /// Dependency records; repeated crate names across kinds/targets are legal.
    Dependencies(Vec<DependencyRecord>),
    /// Deprecated upstream authors response is empty, not missing data.
    Authors,
    /// JSON location profile; static HTML fetching/rendering remains caller-owned.
    Readme(ReadmeLocation),
}
