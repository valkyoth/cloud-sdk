use cloud_sdk::authentication::{
    AuthenticationScope, AuthenticationScopePolicy, MAX_SCOPE_VALUE_BYTES, ScopeRequirement,
    ScopeValue,
};
use cloud_sdk::buffer::{SnapshotEncoder, encode_snapshot_bounded};
use cloud_sdk::transport::{BoundTransport, EndpointPolicyKind};

use super::{Destination, EndpointError, GenerativePath, Route, S3Address, written};
use crate::identity::{Locality, SCALEWAY_PROVIDER_ID};

/// A neutral credential scope and its exact, independently reproducible policy.
///
/// Create a credential's binding from trusted configuration when admitting
/// the credential. Compare that stored scope to the operation's independently
/// selected binding before use. Never relabel a credential from a request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AuthenticationBinding<'a> {
    destination: Destination<'a>,
    audience: ScopeValue<'a>,
    organization: Option<ScopeValue<'a>>,
    project: Option<ScopeValue<'a>>,
}

impl<'a> AuthenticationBinding<'a> {
    /// Admits the exact destination, audience and account for credential storage.
    /// Derive this independently from trusted configuration, not a received URL.
    #[cfg(feature = "alloc")]
    pub fn credential_scope(
        self,
    ) -> Result<crate::credentials::CredentialScope<'a>, crate::credentials::CredentialError> {
        let mut scope = crate::credentials::CredentialScope::new(
            self.destination.service(),
            self.destination.identity(),
            self.audience,
        )?;
        if let Some(org) = self.organization {
            scope = scope.with_organization(org);
        }
        if let Some(project) = self.project {
            scope = scope.with_project(project);
        }
        Ok(scope)
    }

    /// Returns the neutral scope to retain with the selected credential.
    #[must_use]
    pub fn scope(self) -> AuthenticationScope<'a> {
        let mut scope = AuthenticationScope::unscoped()
            .with_provider(SCALEWAY_PROVIDER_ID)
            .with_service(self.destination.service())
            .with_endpoint(self.destination.identity())
            .with_audience(self.audience);
        if let Some(org) = self.organization {
            scope = scope.with_account(org);
        }
        if let Some(project) = self.project {
            scope = scope.with_tenant(project);
        }
        scope
    }

    /// Requires every selected dimension and forbids every absent account field.
    #[must_use]
    pub fn policy(self) -> AuthenticationScopePolicy<'a> {
        use ScopeRequirement::{Forbidden, Required};
        AuthenticationScopePolicy::new(
            Required(SCALEWAY_PROVIDER_ID),
            Required(self.destination.service()),
            Required(self.destination.identity()),
            Required(self.audience),
            self.organization.map_or(Forbidden, Required),
            self.project.map_or(Forbidden, Required),
        )
    }

    /// Verifies the actual transport and previously stored credential scope.
    /// No access to secret bytes is needed.
    pub fn verify(
        self,
        transport: &(impl BoundTransport + ?Sized),
        credential: AuthenticationScope<'_>,
    ) -> Result<(), EndpointError> {
        self.destination.verify_transport(transport)?;
        self.policy()
            .validate(credential)
            .map_err(EndpointError::Authentication)
    }
}

impl<'a> Destination<'a> {
    /// Builds the neutral binding in caller-owned storage. The audience is
    /// private SDK scope metadata, not an HTTP header. A buffer of
    /// [`MAX_SCOPE_VALUE_BYTES`] covers every supported route.
    pub fn authentication(
        self,
        scratch: &'a mut [u8],
    ) -> Result<AuthenticationBinding<'a>, EndpointError> {
        let len = encode_snapshot_bounded(
            self,
            scratch,
            MAX_SCOPE_VALUE_BYTES,
            EndpointError::Capacity,
            encode_audience,
        )?;
        let audience =
            ScopeValue::new(written(scratch, len)?).map_err(EndpointError::InvalidScope)?;
        let organization = self
            .account()
            .organization()
            .map(|org| ScopeValue::new(org.as_str()))
            .transpose()
            .map_err(EndpointError::InvalidScope)?;
        let project = self
            .account()
            .project()
            .map(|id| ScopeValue::new(id.as_str()))
            .transpose()
            .map_err(EndpointError::InvalidScope)?;
        Ok(AuthenticationBinding {
            destination: self,
            audience,
            organization,
            project,
        })
    }
}

// Components are closed enums or validated names excluding ':'. The neutral
// policy separately binds provider, service, origin, organization and project.
fn encode_audience(
    destination: Destination<'_>,
    writer: &mut SnapshotEncoder<'_, EndpointError>,
) -> Result<(), EndpointError> {
    writer.string(destination.partition().as_str())?;
    writer.string(match destination.policy().kind() {
        EndpointPolicyKind::AcknowledgedCustom => ":custom:",
        _ => ":official:",
    })?;
    writer.string(match destination.locality() {
        Locality::Global => "global",
        Locality::Regional(region) => region.as_str(),
        Locality::Zonal(zone) => zone.as_str(),
    })?;
    match destination.route {
        Route::Control(route) => {
            writer.string(":control:")?;
            writer.string(route.version().as_str())
        }
        Route::S3(_, S3Address::Regional) => writer.string(":s3:regional"),
        Route::S3(_, S3Address::Path(bucket)) => {
            writer.string(":s3:path:")?;
            writer.string(bucket.as_str())
        }
        Route::S3(_, S3Address::VirtualHosted(bucket)) => {
            writer.string(":s3:virtual:")?;
            writer.string(bucket.as_str())
        }
        Route::Sqs(_) => writer.string(":sqs"),
        Route::Sns(_) => writer.string(":sns"),
        Route::Registry(_, namespace) => {
            writer.string(":registry:v2:")?;
            writer.string(namespace.as_str())
        }
        Route::Cockpit(_, kind, id) => {
            writer.string(":cockpit:")?;
            writer.string(kind.label())?;
            writer.byte(b':')?;
            writer.string(id.as_str())
        }
        Route::Generative(GenerativePath::Project) => writer.string(":generative:v1:project"),
        Route::Generative(GenerativePath::DefaultProject) => {
            writer.string(":generative:v1:default")
        }
    }
}
