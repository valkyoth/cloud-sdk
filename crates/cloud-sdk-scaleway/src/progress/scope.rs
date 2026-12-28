use cloud_sdk::ServiceId;
use cloud_sdk::authentication::ScopeValue;
use cloud_sdk::operation::OperationId;
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};
use core::fmt;

use super::ProgressError;

/// One local throttle partition. Use a nonsecret account identity, never
/// the key itself. Separate gate instances have no shared mutable state.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct RateScope<'a> {
    service: ServiceId,
    account: ScopeValue<'a>,
    partition: Option<ScopeValue<'a>>,
}

impl<'a> RateScope<'a> {
    /// Selects one Scaleway service and account or organization.
    #[must_use]
    pub const fn new(service: ServiceId, account: ScopeValue<'a>) -> Self {
        Self {
            service,
            account,
            partition: None,
        }
    }

    /// Further narrows a gate, for example to a project, region or model.
    #[must_use]
    pub const fn with_partition(mut self, partition: ScopeValue<'a>) -> Self {
        self.partition = Some(partition);
        self
    }
}

impl fmt::Debug for RateScope<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RateScope([redacted])")
    }
}

/// Binding held constant throughout one traversal.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct PageScope<'a> {
    rate: RateScope<'a>,
    operation: OperationId,
    endpoint: EndpointIdentity<'a>,
    selection: ScopeValue<'a>,
}

impl<'a> PageScope<'a> {
    /// Binds an independently admitted HTTPS endpoint and the exact operation.
    /// The caller's selection identity must distinguish resource paths, filters,
    /// sorting and locality. Do not truncate or log this identity.
    pub fn new(
        rate: RateScope<'a>,
        operation: OperationId,
        endpoint: EndpointIdentity<'a>,
        selection: ScopeValue<'a>,
    ) -> Result<Self, ProgressError> {
        if endpoint.scheme() != EndpointScheme::Https {
            return Err(ProgressError::ScopeMismatch);
        }
        Ok(Self {
            rate,
            operation,
            endpoint,
            selection,
        })
    }

    /// Returns the account and service partition shared with the rate gate.
    #[must_use]
    pub const fn rate_scope(self) -> RateScope<'a> {
        self.rate
    }

    /// The exact operation assigned to this traversal.
    #[must_use]
    pub const fn operation(self) -> OperationId {
        self.operation
    }
}

impl fmt::Debug for PageScope<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PageScope([redacted])")
    }
}
