#![no_std]
#![doc = include_str!("../README.md")]

#[cfg(all(test, feature = "alloc"))]
mod allocation;
#[cfg(feature = "alloc")]
extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

#[cfg(feature = "cockpit")]
pub mod cockpit;
#[cfg(feature = "alloc")]
pub mod control;
#[cfg(any(feature = "registry", feature = "ingestion"))]
pub mod cost;
#[cfg(feature = "alloc")]
pub mod credentials;
pub mod endpoint;
#[cfg(feature = "generative")]
pub mod generative;
pub mod identity;
#[cfg(feature = "ingestion")]
pub mod ingestion;
#[cfg(any(feature = "queues", feature = "topics"))]
pub mod messaging;
pub mod progress;
#[cfg(feature = "queues")]
pub mod queues;
#[cfg(feature = "registry")]
pub mod registry;
pub mod service;
#[cfg(feature = "sigv4")]
pub mod signing;
#[cfg(feature = "s3")]
pub mod storage;
#[cfg(feature = "topics")]
pub mod topics;
#[cfg(feature = "alloc")]
pub mod transfer;
pub mod wire;
#[cfg(all(test, any(feature = "registry", feature = "generative")))]
mod witness;
pub mod workflow;

pub use identity::{SCALEWAY_PROVIDER_ID, Scaleway};
