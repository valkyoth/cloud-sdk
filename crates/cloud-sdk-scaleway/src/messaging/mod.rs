//! Typed AWS Query preparation and C7/C9 signed one-attempt execution.
//! Only provider-defined operations can be prepared. No credentials or I/O
//! are used until explicitly selecting a session and submitting a request.
//!
//! ```
//! use cloud_sdk::transport::{BlockingAuthorizedRawHttpExecutor, DeliveryClassified};
//! use cloud_sdk_scaleway::messaging::{
//!     Budget, Error, Observation, Operation, Prepared, Response, Scratch, Session,
//! };
//!
//! fn submit<T: Operation, E: BlockingAuthorizedRawHttpExecutor>(
//!     session: &mut Session<'_>, executor: &E, query: Prepared<'_, T>,
//!     next_nonce: u64, budget: Budget, probe: impl Fn() -> Observation,
//!     scratch: Scratch<'_>,
//! ) -> Result<Response<T::Output>, Error>
//! where E::Error: DeliveryClassified {
//!     session.submit_blocking(executor, query, next_nonce, budget, probe, scratch)
//! }
//! ```

mod action;
mod attribute;
mod batch;
mod budget;
mod error;
mod exchange;
mod execute;
mod form;
mod identity;
#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
mod native;
mod policy;
mod prepared;
mod response;
mod session;
mod storage;
mod value;

pub use action::{Action, Effect, Permission, Permissions};
pub use attribute::{ArrayValue, Attribute, AttributeValue, Deduplication, Message};
pub use batch::{Batch, Entry, Failure, Outcome};
pub use budget::{Budget, Observation};
pub use error::{Error, Fault, FaultKind};
pub use execute::Scratch;
pub use identity::{QueueArn, Region, Scope};
#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
pub use native::Native;
pub use policy::{Direction, Support, Vocabulary};
pub use prepared::{Intent, Operation, Prepared, Response};
pub use session::{Completion, Session, Submission};
pub use storage::Protected;

pub(crate) use attribute::add_message;
pub(crate) use batch::{FAILURE, batch_ids, decode_batch};
pub(crate) use form::{Fields, key};
pub(crate) use identity::valid_name;
pub(crate) use prepared::{operation, sealed};
#[cfg(feature = "queues")]
pub(crate) use response::text;
pub(crate) use response::{Node, boolean, child, leaf, message_id, number, optional, required};
pub(crate) use storage::{copy, push, render};
pub(crate) use value::{attribute_name, binary_len, decimal, dedup_id, valid_chars};

/// Maximum unencoded payload bytes per individual message, including attributes.
pub const MAX_MESSAGE_BYTES: usize = 262_144;
/// Maximum supported entries for an atomic request with per-entry results.
pub const MAX_BATCH: usize = 10;
/// Caller-independent ceiling on a complete XML response.
pub const MAX_RESPONSE_BYTES: usize = cloud_sdk::operation::LARGE_BODY_BYTES;
/// Hard ceiling on encoded request bytes. A smaller scratch buffer may be supplied.
pub const MAX_REQUEST_BYTES: usize = cloud_sdk::operation::LARGE_BODY_BYTES;
