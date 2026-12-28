//! Control-plane clients. The official constructors own named-header injection.
//!
//! The request policy binds a single API version, account, service and locality.
//! Transport errors retain delivery information but are never retried here.

use crate::endpoint::{ControlPlane, Destination, EndpointError};
use crate::identity::AccountScope;
use cloud_sdk::operation::PreparedExecutionError;
use cloud_sdk::transport::BoundTransport;
use core::fmt;

#[cfg(feature = "control")]
mod api;
#[cfg(feature = "control")]
pub use api::*;
#[cfg(feature = "control")]
pub mod execute;

mod nodes;
pub use nodes::{EdgeNodes, edge_route};
#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
mod native;
#[cfg(any(feature = "blocking-rustls", feature = "async-rustls"))]
pub use native::{AdapterError, RequestTimeouts};

/// A shared provider client restricted to one independently chosen service scope.
#[derive(Clone)]
pub struct ControlClient<'a, T> {
    destination: Destination<'a>,
    transport: T,
}

impl<'a, T: BoundTransport> ControlClient<'a, T> {
    /// Integrate an operator-supplied transport with the official control plane.
    ///
    /// The caller must trust it to report its destination accurately, enforce the
    /// request policy and inject only the intended X-Auth-Token. It must not
    /// follow redirects or retry internally. Prefer the built-in adapters.
    pub fn with_trusted_transport(
        route: ControlPlane,
        account: AccountScope<'a>,
        transport: T,
    ) -> Result<Self, EndpointError> {
        let destination = Destination::control(route, account)?;
        destination.verify_transport(&transport)?;
        Ok(Self {
            destination,
            transport,
        })
    }

    /// The immutable, credential-free route and account binding.
    #[must_use]
    pub const fn destination(&self) -> Destination<'a> {
        self.destination
    }
}

impl<T> fmt::Debug for ControlClient<'_, T> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("ControlClient([redacted])")
    }
}

/// A checked control-plane execution did not produce the expected result.
#[non_exhaustive]
pub enum ControlError<E> {
    /// Operation, destination, policy or credential scope mismatch.
    Preparation,
    /// Prepared execution, including a transport or unexpected HTTP status.
    Execution(PreparedExecutionError<E>),
    /// The response was not a complete, valid provider document.
    Document,
    /// A collection, field or wire length exceeded the reviewed maximum.
    Limit,
    /// Protected or bounded response storage could not be allocated.
    Allocation,
}

impl<E> fmt::Display for ControlError<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Preparation => "Scaleway operation preparation failed",
            Self::Execution(error) => return error.fmt(out),
            Self::Document => "invalid Scaleway response",
            Self::Limit => "Scaleway response exceeds the operation limit",
            Self::Allocation => "Scaleway response allocation failed",
        })
    }
}

impl<E> fmt::Debug for ControlError<E> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, out)
    }
}

impl<E> core::error::Error for ControlError<E> {}

#[cfg(test)]
mod tests;
