use cloud_sdk::authentication::{ScopeRequirement, ScopeValue};
use cloud_sdk::operation::{
    CostIntent, OperationId, OperationImpact, OperationMetadata, PreparedRequest, ReplayPolicy,
    RetryEligibility,
};
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};
use cloud_sdk::{Method, ServiceId};

use super::{ReadRequest, WorkflowError};
use crate::SCALEWAY_PROVIDER_ID;

/// Independent impact and cost dimensions, including billable reads.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Risk {
    /// Ordinary read with no known charge.
    Read,
    /// State change without destruction or a known charge.
    Mutation,
    /// Destructive state change without a known charge.
    Destructive,
    /// Read requiring a price and spending ceiling.
    BillableRead,
    /// State change requiring a price and spending ceiling.
    BillableMutation,
    /// Both destructive and cost-bearing, never merely a cost approval.
    BillableDestructive,
}

impl Risk {
    /// Classifies the complete impact/cost cross product without guessing
    /// intent from operation names or HTTP verbs.
    #[must_use]
    pub const fn from_metadata(metadata: OperationMetadata) -> Self {
        match (metadata.impact(), metadata.cost_intent()) {
            (OperationImpact::ReadOnly, CostIntent::NoKnownCost) => Self::Read,
            (OperationImpact::Mutation, CostIntent::NoKnownCost) => Self::Mutation,
            (OperationImpact::Destructive, CostIntent::NoKnownCost) => Self::Destructive,
            (OperationImpact::ReadOnly, CostIntent::MayIncurCost) => Self::BillableRead,
            (OperationImpact::Mutation, CostIntent::MayIncurCost) => Self::BillableMutation,
            (OperationImpact::Destructive, CostIntent::MayIncurCost) => Self::BillableDestructive,
        }
    }
}

/// Source-owned descriptor for one generated method. No repetition is
/// admitted by default, even if core metadata allows explicit retry policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OperationPolicy {
    service: ServiceId,
    operation: OperationId,
    method: Method,
    metadata: OperationMetadata,
    pub(super) replay: ReplayPolicy,
    pub(super) observation_required: bool,
}

impl OperationPolicy {
    /// Use reviewed descriptor constants, not fields read back from a request.
    #[must_use]
    pub const fn new(
        service: ServiceId,
        operation: OperationId,
        method: Method,
        metadata: OperationMetadata,
    ) -> Self {
        Self {
            service,
            operation,
            method,
            metadata,
            replay: ReplayPolicy::SingleAttempt,
            observation_required: false,
        }
    }

    /// Sets the maximum source-admitted repetition policy for permits.
    /// Reconciliation additionally requires an independent idempotency key.
    #[must_use]
    pub const fn with_replay(mut self, maximum: ReplayPolicy) -> Self {
        self.replay = maximum;
        self
    }

    /// Requires an affirmative operation-specific state observation.
    #[must_use]
    pub const fn require_remote_check(mut self) -> Self {
        self.observation_required = true;
        self
    }

    /// Returns the reviewed service identifier.
    #[must_use]
    pub const fn service(self) -> ServiceId {
        self.service
    }

    /// Returns the reviewed operation identifier.
    #[must_use]
    pub const fn operation(self) -> OperationId {
        self.operation
    }

    /// Returns the reviewed method.
    #[must_use]
    pub const fn method(self) -> Method {
        self.method
    }

    /// Returns the exact core metadata required during preparation.
    #[must_use]
    pub const fn metadata(self) -> OperationMetadata {
        self.metadata
    }

    /// Returns both authority dimensions.
    #[must_use]
    pub const fn risk(self) -> Risk {
        Risk::from_metadata(self.metadata)
    }

    /// Returns the source-admitted ceiling, not an instruction to retry.
    #[must_use]
    pub const fn replay_policy(self) -> ReplayPolicy {
        self.replay
    }

    /// Binds the final request. All subsequent dispatch uses this request;
    /// neither a confirmation nor an attempt accepts a replacement body.
    pub fn bind<'r>(
        self,
        prepared: PreparedRequest<'r>,
    ) -> Result<BoundOperation<'r>, WorkflowError> {
        if prepared.service().provider_id() != SCALEWAY_PROVIDER_ID
            || prepared.service().service_id() != self.service
            || prepared.operation_id() != Some(self.operation)
            || prepared.transport_request().method() != self.method
            || prepared.metadata() != self.metadata
        {
            return Err(WorkflowError::OperationMismatch);
        }
        if self.replay != ReplayPolicy::SingleAttempt
            && self.metadata.retry_eligibility() != RetryEligibility::ExplicitPolicy
        {
            return Err(WorkflowError::ReplayForbidden);
        }
        Ok(BoundOperation {
            policy: self,
            prepared,
        })
    }
}

/// Non-cloneable review boundary for an exact, already prepared operation.
#[must_use]
pub struct BoundOperation<'r> {
    pub(super) policy: OperationPolicy,
    pub(super) prepared: PreparedRequest<'r>,
}

impl<'r> BoundOperation<'r> {
    /// Returns the source-owned risk descriptor.
    #[must_use]
    pub const fn policy(&self) -> OperationPolicy {
        self.policy
    }

    /// Admits only ordinary, non-billable GET/HEAD reads. Operations needing
    /// additional provider authorization cannot use this path.
    pub fn read(self) -> Result<ReadRequest<'r>, WorkflowError> {
        if self.policy.risk() != Risk::Read
            || !matches!(self.policy.method, Method::Get | Method::Head)
            || self.policy.observation_required
            || self.prepared.authorization_evidence_required()
        {
            return Err(WorkflowError::ConfirmationRequired);
        }
        Ok(ReadRequest(self.prepared))
    }
}

/// Trusted destination and nonsecret account/project and organization IDs.
/// At least one identity is always present.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WorkflowScope<'a> {
    pub(super) endpoint: EndpointIdentity<'a>,
    pub(super) account: Option<ScopeValue<'a>>,
    pub(super) tenant: Option<ScopeValue<'a>>,
}

impl<'a> WorkflowScope<'a> {
    /// Derive consent scope from independently selected trusted configuration.
    /// An unscoped catalog destination cannot authorize a paid read or mutation.
    pub fn from_destination(
        destination: crate::endpoint::Destination<'a>,
    ) -> Result<Self, WorkflowError> {
        let scope = destination.account();
        let organization = scope
            .organization()
            .map(|org| ScopeValue::new(org.as_str()))
            .transpose()
            .map_err(|_| WorkflowError::ScopeMismatch)?;
        let project = scope
            .project()
            .map(|project| ScopeValue::new(project.as_str()))
            .transpose()
            .map_err(|_| WorkflowError::ScopeMismatch)?;
        if organization.is_none() && project.is_none() {
            return Err(WorkflowError::ScopeMismatch);
        }
        Self::checked(destination.identity(), organization, project)
    }

    /// Creates a project-scoped binding (the neutral tenant).
    pub fn new(
        endpoint: EndpointIdentity<'a>,
        project: ScopeValue<'a>,
    ) -> Result<Self, WorkflowError> {
        Self::checked(endpoint, None, Some(project))
    }

    /// Creates an organization-only binding when no project applies.
    pub fn organization(
        endpoint: EndpointIdentity<'a>,
        organization: ScopeValue<'a>,
    ) -> Result<Self, WorkflowError> {
        Self::checked(endpoint, Some(organization), None)
    }

    fn checked(
        endpoint: EndpointIdentity<'a>,
        account: Option<ScopeValue<'a>>,
        tenant: Option<ScopeValue<'a>>,
    ) -> Result<Self, WorkflowError> {
        if endpoint.scheme() != EndpointScheme::Https {
            return Err(WorkflowError::ScopeMismatch);
        }
        Ok(Self {
            endpoint,
            account,
            tenant,
        })
    }

    /// Adds the exact organization (the neutral account) to the project binding.
    #[must_use]
    pub const fn with_organization(mut self, organization: ScopeValue<'a>) -> Self {
        self.account = Some(organization);
        self
    }

    pub(super) fn validate(self, prepared: &PreparedRequest<'_>) -> Result<(), WorkflowError> {
        let auth = prepared.authentication_policy();
        if !prepared.service().endpoint_policy().admits(self.endpoint)
            || !compatible(auth.provider_requirement(), Some(SCALEWAY_PROVIDER_ID))
            || !compatible(
                auth.service_requirement(),
                Some(prepared.service().service_id()),
            )
            || !compatible(auth.endpoint_requirement(), Some(self.endpoint))
            || !compatible(auth.account_requirement(), self.account)
            || !compatible(auth.tenant_requirement(), self.tenant)
        {
            return Err(WorkflowError::ScopeMismatch);
        }
        Ok(())
    }
}

fn compatible<T: Eq>(requirement: ScopeRequirement<T>, value: Option<T>) -> bool {
    match requirement {
        ScopeRequirement::Required(expected) => value == Some(expected),
        ScopeRequirement::Optional(expected) => value.is_none_or(|value| value == expected),
        // A review identity may be more specific than the transport's scope.
        ScopeRequirement::Forbidden => true,
    }
}

/// Correlation for a task or batch. The caller's exact selection distinguishes
/// resource, locality and invocation, not merely a product or HTTP authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WorkflowKey<'a> {
    policy: OperationPolicy,
    scope: WorkflowScope<'a>,
    selection: ScopeValue<'a>,
}

impl<'a> WorkflowKey<'a> {
    /// Binds the originating operation, scope and invocation identity.
    #[must_use]
    pub const fn new(
        policy: OperationPolicy,
        scope: WorkflowScope<'a>,
        selection: ScopeValue<'a>,
    ) -> Self {
        Self {
            policy,
            scope,
            selection,
        }
    }
}
