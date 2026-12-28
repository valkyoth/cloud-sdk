use cloud_sdk::ServiceId;
use cloud_sdk::authentication::{
    AuthenticationScope, AuthenticationScopePolicy, ScopeRequirement, ScopeValue,
};
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};
use core::fmt;

use super::CredentialError;

use crate::SCALEWAY_PROVIDER_ID as PROVIDER;

/// Exact, immutable credential bindings for one trusted destination.
///
/// The service and audience must identify the operation's product and security
/// domain, including any regional or issuer distinction not in the endpoint.
/// A missing project or organization means absent, never wildcard. This is not
/// a URL admission policy: use the provider's reviewed authority selection.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct CredentialScope<'a> {
    service: ServiceId,
    endpoint: EndpointIdentity<'a>,
    audience: ScopeValue<'a>,
    project: Option<ScopeValue<'a>>,
    organization: Option<ScopeValue<'a>>,
}

impl<'a> CredentialScope<'a> {
    /// Binds the Scaleway provider, service, normalized HTTPS origin and audience.
    pub fn new(
        service: ServiceId,
        endpoint: EndpointIdentity<'a>,
        audience: ScopeValue<'a>,
    ) -> Result<Self, CredentialError> {
        if endpoint.scheme() != EndpointScheme::Https {
            return Err(CredentialError::InsecureEndpoint);
        }
        Ok(Self {
            service,
            endpoint,
            audience,
            project: None,
            organization: None,
        })
    }

    /// Requires an exact project (the neutral tenant field).
    #[must_use]
    pub const fn with_project(mut self, project: ScopeValue<'a>) -> Self {
        self.project = Some(project);
        self
    }

    /// Requires an exact organization (the neutral account field).
    #[must_use]
    pub const fn with_organization(mut self, organization: ScopeValue<'a>) -> Self {
        self.organization = Some(organization);
        self
    }

    /// Returns the complete assigned identity for a neutral authenticated adapter.
    #[must_use]
    pub const fn authentication_scope(self) -> AuthenticationScope<'a> {
        let mut scope = AuthenticationScope::unscoped()
            .with_provider(PROVIDER)
            .with_service(self.service)
            .with_endpoint(self.endpoint)
            .with_audience(self.audience);
        if let Some(project) = self.project {
            scope = scope.with_tenant(project);
        }
        if let Some(organization) = self.organization {
            scope = scope.with_account(organization);
        }
        scope
    }

    /// Returns the strict policy for the prepared request. Nothing is optional.
    #[must_use]
    pub fn authentication_policy(self) -> AuthenticationScopePolicy<'a> {
        use ScopeRequirement::{Forbidden, Required};
        AuthenticationScopePolicy::new(
            Required(PROVIDER),
            Required(self.service),
            Required(self.endpoint),
            Required(self.audience),
            self.organization.map_or(Forbidden, Required),
            self.project.map_or(Forbidden, Required),
        )
    }

    pub(super) fn check(self, request: CredentialScope<'_>) -> Result<(), CredentialError> {
        request
            .authentication_policy()
            .validate(self.authentication_scope())
            .map_err(CredentialError::Scope)
    }
}

impl fmt::Debug for CredentialScope<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CredentialScope([redacted])")
    }
}
