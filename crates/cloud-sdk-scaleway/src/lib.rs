#![no_std]
#![doc = include_str!("../README.md")]

#[cfg(feature = "alloc")]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod endpoint;
pub mod identity;
pub mod service;

pub use identity::{SCALEWAY_PROVIDER_ID, Scaleway};
