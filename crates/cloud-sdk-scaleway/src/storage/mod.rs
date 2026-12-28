//! Closed, project-bound Object Storage operations. See docs/SCALEWAY_STORAGE.md.
//! No custom origins, arbitrary requests, implicit account discovery or retries.

pub mod access;
mod action;
pub mod bucket;
mod build;
mod digest;
mod document;
mod error;
mod execute;
pub mod multipart;
pub mod object;
mod permit;
mod request;
mod response;
mod risk;
mod route;
#[cfg(test)]
mod tests;
mod text;
mod transfer;
pub use transfer::{RangedDownload, SigningSnapshot, StorageClock, UploadEncoding, UploadStream};
mod xml;

pub use action::Action;
pub use digest::Checksum;
pub use error::{Code, Error, Result};
pub use execute::{Access, Scratch};
pub use permit::Budget;
pub use request::{Approved, Intent, Request};
pub use response::Reply;
pub use route::{EndpointStorage, ObjectKey, Storage};
pub use text::{Bytes, Text};

/// Maximum XML error document accepted, even when success has no body.
pub const ERROR_LIMIT: usize = 16 * 1024;
