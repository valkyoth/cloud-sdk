//! Scaleway Container Registry Distribution v2. Each request is explicit,
//! one-shot, scoped to one repository and has a typed result. No redirects,
//! retries, discovery, token exchange, remote descriptor retrieval or builds.
//!
//! Start with [`Repository`] and [`Client`]. See `docs/SCALEWAY_REGISTRY.md`
//! for the pinned operation set and the adapter trust boundary.
//!
//! ```
//! use cloud_sdk_scaleway::{
//!     identity::{ProjectId, Region},
//!     registry::{Blob, Digest, Manifest, ManifestType, Reference, Repository},
//! };
//! # fn main() -> Result<(), Box<dyn core::error::Error>> {
//! let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
//! let repo = Repository::new(project, Region::FrPar, "team/app")?;
//! assert_eq!(repo.destination().identity().host(), "rg.fr-par.scw.cloud");
//! let index = Manifest::parse(ManifestType::OciIndex, br#"{"schemaVersion":2,"manifests":[]}"#)?;
//! let pinned = Reference::from(index.content().digest);
//! assert_eq!(pinned.digest(), Some(Digest::of(index.as_bytes())));
//! assert_eq!(index.content(), Blob::of(index.as_bytes())?);
//! # Ok(())
//! # }
//! ```
//!
//! A pull with an existing adapter. Nothing reads a profile or selects a token.
//!
//! ```
//! use cloud_sdk::transport::{BlockingAuthorizedRawHttpExecutor, DeliveryClassified};
//! use cloud_sdk_scaleway::registry::{Access, Client, Failure, Manifest, Reference};
//!
//! fn pull<T>(client: &Client<'_, T>, reference: Reference<'_>, access: Access<'_>)
//!     -> Result<Manifest, Failure>
//! where
//!     T: BlockingAuthorizedRawHttpExecutor,
//!     T::Error: DeliveryClassified,
//! {
//!     client.get_manifest(reference).map_err(Failure::not_sent)?.execute_blocking(access)
//! }
//! ```
//!
//! A proposed change is not executable until explicitly confirmed.
//!
//! ```compile_fail
//! use cloud_sdk::transport::{BlockingAuthorizedRawHttpExecutor, DeliveryClassified};
//! use cloud_sdk_scaleway::registry::{Access, Blob, Client};
//! fn implicit_write<T: BlockingAuthorizedRawHttpExecutor>(client: &Client<'_, T>, blob: Blob)
//! where T::Error: DeliveryClassified {
//!     let Ok(write) = client.start_upload(blob) else { return; };
//!     let _ = write.execute_blocking(Access::anonymous());
//! }
//! ```
//!
//! Upload progress cannot be copied for a second attempt.
//!
//! ```compile_fail
//! use cloud_sdk_scaleway::registry::Upload;
//! fn duplicate(upload: Upload<'_>) {
//!     let _ = upload.clone();
//! }
//! ```

mod access;
mod challenge;
mod client;
mod dispatch;
mod error;
mod json;
mod manifest;
mod model;
#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
mod native;
mod request;
mod response;
mod source;
mod stream;
mod streamed;
mod target;
mod transfer;
mod upload;

pub use access::Access;
pub use challenge::Challenge;
pub use client::{Call, Client, Write};
pub use error::{Code, Error, Failure};
pub use manifest::{
    Descriptor, DescriptorRole, MAX_DESCRIPTORS, MAX_MANIFEST_BYTES, Manifest, ManifestType,
    Platform,
};
pub use model::{Blob, Digest, Reference, Repository};
#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
pub use native::RequestTimeouts;
pub use request::Operation;
pub use response::{BlobData, Metadata};
pub use stream::{Download, LocalVerifiedSink, SinkError, VerifiedSink};
pub use streamed::{StreamCall, StreamWrite};
pub use transfer::DownloadError;
pub use upload::{MAX_UPLOAD_CHUNK_BYTES, Upload};

#[cfg(test)]
mod tests;
