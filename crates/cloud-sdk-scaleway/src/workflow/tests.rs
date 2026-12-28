use super::*;
use crate::SCALEWAY_PROVIDER_ID;
use cloud_sdk::authentication::{AuthenticationScopePolicy, ScopeRequirement, ScopeValue};
use cloud_sdk::operation::*;
use cloud_sdk::transport::{
    DeliveryPhase, EndpointIdentity, EndpointPolicy, EndpointScheme, MediaType, RawResponsePolicy,
    RequestTarget, ResponseMediaPolicy, StatusCode, TransportRequest,
};
use cloud_sdk::{Method, operation_id, service_id};

mod batch;
mod dispatch;
mod policy;
mod recovery;
mod task;
mod wire;

#[test]
fn independent_destination_binds_organization_and_project_in_their_own_slots() {
    use crate::endpoint::{ControlPlane, Destination};
    use crate::identity::{
        AccountScope, ApiVersion, Locality, LocalityPolicy, OrganizationId, ProjectId,
    };
    let route = ok(ControlPlane::new(
        service_id!("account"),
        ApiVersion::V3,
        Locality::Global,
        LocalityPolicy::Global,
    ));
    let destination = |scope| ok(Destination::control(route, scope));
    let id = "11111111-1111-4111-8111-111111111111";
    let organization = ok(OrganizationId::new(id));
    let project = ok(ProjectId::new(id));
    let org_only = ok(WorkflowScope::from_destination(destination(
        AccountScope::Organization(organization),
    )));
    let project_only = ok(WorkflowScope::from_destination(destination(
        AccountScope::Project(project),
    )));
    assert_ne!(org_only, project_only);
    assert_eq!(
        org_only,
        ok(WorkflowScope::organization(endpoint(), value(id)))
    );
    assert_eq!(project_only, ok(WorkflowScope::new(endpoint(), value(id))));
    assert_eq!(
        WorkflowScope::from_destination(destination(AccountScope::Unscoped)),
        Err(WorkflowError::ScopeMismatch)
    );
    for project in [
        project,
        ok(ProjectId::new("22222222-2222-4222-8222-222222222222")),
    ] {
        let dst = destination(AccountScope::OrganizationProject {
            organization,
            project,
        });
        let scope = ok(WorkflowScope::from_destination(dst));
        let mut scratch = [0; 512];
        let policy = ok(dst.authentication(&mut scratch)).policy();
        assert_eq!(
            scope.account.map(ScopeRequirement::Required),
            Some(policy.account_requirement())
        );
        assert_eq!(
            scope.tenant.map(ScopeRequirement::Required),
            Some(policy.tenant_requirement())
        );
    }
}

fn ok<T, E>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|_| unreachable!("invalid fixture"))
}

fn time(seconds: u64) -> PermitTimestamp {
    PermitTimestamp::from_seconds(seconds)
}

fn endpoint() -> EndpointIdentity<'static> {
    ok(EndpointIdentity::new(
        EndpointScheme::Https,
        "api.scaleway.com",
        443,
        "/",
    ))
}

fn value(text: &'static str) -> ScopeValue<'static> {
    ok(ScopeValue::new(text))
}

fn scope() -> WorkflowScope<'static> {
    ok(WorkflowScope::new(endpoint(), value("project"))).with_organization(value("organization"))
}

fn workflow(selection: &'static str) -> WorkflowKey<'static> {
    WorkflowKey::new(mutation(), scope(), value(selection))
}

fn policy(impact: OperationImpact, cost: CostIntent) -> OperationPolicy {
    let (method, semantics) = match impact {
        OperationImpact::ReadOnly => (Method::Get, RequestSemantics::Safe),
        OperationImpact::Mutation => (Method::Put, RequestSemantics::Idempotent),
        OperationImpact::Destructive => (Method::Delete, RequestSemantics::Idempotent),
    };
    let metadata = ok(OperationMetadata::new(
        impact,
        semantics,
        RetryEligibility::ExplicitPolicy,
        cost,
        RequestIdPolicy::Discard,
    ));
    OperationPolicy::new(
        service_id!("compute"),
        operation_id!("resource_action"),
        method,
        metadata,
    )
}

fn read() -> OperationPolicy {
    policy(OperationImpact::ReadOnly, CostIntent::NoKnownCost)
}

fn mutation() -> OperationPolicy {
    policy(OperationImpact::Mutation, CostIntent::NoKnownCost)
}

fn prepared(policy: OperationPolicy, body: &'static [u8]) -> PreparedRequest<'static> {
    prepare(
        policy,
        body,
        ProviderService::new(
            SCALEWAY_PROVIDER_ID,
            policy.service(),
            EndpointPolicy::fixed(endpoint()),
        ),
    )
    .with_operation_id(policy.operation())
    .with_replayable_body()
}

fn prepare<'a>(
    policy: OperationPolicy,
    body: &'a [u8],
    service: ProviderService<'a>,
) -> PreparedRequest<'a> {
    use ScopeRequirement::{Forbidden, Required};
    let target = ok(RequestTarget::new("/resources/fixture"));
    let response = ok(ResponsePolicy::new(
        &[StatusCode::OK],
        ContentTypePolicy::Required(&[MediaType::JSON]),
        ResponseBodyPolicy::Required,
        128,
    ));
    let auth = AuthenticationScopePolicy::new(
        Required(SCALEWAY_PROVIDER_ID),
        Required(policy.service()),
        Forbidden,
        Forbidden,
        Required(value("organization")),
        Required(value("project")),
    );
    let raw = ok(RawResponsePolicy::new(
        128,
        128,
        ResponseMediaPolicy::Required(&[MediaType::JSON]),
        ResponseMediaPolicy::Required(&[MediaType::JSON]),
        &[],
        0,
    ));
    ok(PreparedRequest::new(
        TransportRequest::new(policy.method(), target).with_body(body),
        service,
        policy.metadata(),
        response,
        auth,
        raw,
        RequestBodySensitivity::Public,
    ))
}

fn intent(approval: Approval) -> Confirmation<'static> {
    confirmation(scope(), approval, RemoteState::Satisfied, b"review-1")
}

fn confirmation(
    scope: WorkflowScope<'static>,
    approval: Approval,
    state: RemoteState,
    context: &'static [u8],
) -> Confirmation<'static> {
    Confirmation::new(
        scope,
        ok(PermitContext::new(context)),
        ok(PermitValidity::new(time(10), time(20))),
        approval,
        state,
    )
}

fn cost() -> PlanCost {
    ok(PlanCost::new(ok(CurrencyCode::new("EUR")), 2, 100, 120))
}

fn plan<'a>(
    policy: OperationPolicy,
    body: &'static [u8],
    confirmation: Confirmation<'static>,
    output: &'a mut [u8],
) -> ConfirmedPlan<'a> {
    let bound = ok(policy.bind(prepared(policy, body)));
    ok(ok(bound.confirm(confirmation)).exact(output))
}

fn key(tag: &'static [u8; 16]) -> PermitIdempotencyKey<'static> {
    ok(PermitIdempotencyKey::new(tag))
}
