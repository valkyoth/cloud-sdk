use super::*;
use cloud_sdk::retry::{DigestAlgorithm, FingerprintHasher};

#[test]
fn bind_requires_complete_descriptor_and_provider() {
    let expected = mutation();
    let request = prepared(expected, b"body");
    let alternate = operation_id!("other");
    let other = service_id!("different");
    let service =
        |provider, id| ProviderService::new(provider, id, EndpointPolicy::fixed(endpoint()));
    let wrong_provider = service(cloud_sdk::provider_id!("other"), expected.service());
    let no_id = prepare(expected, b"", request.service());
    for candidate in [
        no_id,
        request.with_operation_id(alternate),
        prepare(expected, b"body", wrong_provider).with_operation_id(expected.operation()),
        prepare(expected, b"body", service(SCALEWAY_PROVIDER_ID, other))
            .with_operation_id(expected.operation()),
        prepared(
            policy(OperationImpact::Mutation, CostIntent::MayIncurCost),
            b"body",
        ),
    ] {
        assert_eq!(
            expected.bind(candidate).err(),
            Some(WorkflowError::OperationMismatch)
        );
    }
    let different_method = OperationPolicy::new(
        expected.service(),
        expected.operation(),
        Method::Post,
        expected.metadata(),
    );
    assert_eq!(
        different_method.bind(request).err(),
        Some(WorkflowError::OperationMismatch)
    );
    assert_eq!(ok(expected.bind(request)).policy(), expected);
}

#[test]
fn explicit_billing_and_destructive_approvals_do_not_substitute() {
    let billable = CostIntent::MayIncurCost;
    for (policy, wrong) in [
        (mutation(), Approval::Destructive),
        (
            policy(OperationImpact::Destructive, CostIntent::NoKnownCost),
            Approval::Mutation,
        ),
        (
            policy(OperationImpact::ReadOnly, billable),
            Approval::BillableMutation(cost()),
        ),
        (
            policy(OperationImpact::Mutation, billable),
            Approval::Mutation,
        ),
        (
            policy(OperationImpact::Destructive, billable),
            Approval::BillableMutation(cost()),
        ),
        (
            policy(OperationImpact::Destructive, billable),
            Approval::Destructive,
        ),
    ] {
        let bound = || ok(policy.bind(prepared(policy, b"")));
        assert_eq!(
            bound().read().err(),
            Some(WorkflowError::ConfirmationRequired)
        );
        assert_eq!(
            bound().confirm(intent(wrong)).err(),
            Some(WorkflowError::WrongApproval)
        );
    }
    let bound = ok(read().bind(prepared(read(), b"")));
    assert_eq!(
        bound.confirm(intent(Approval::Mutation)).err(),
        Some(WorkflowError::UnnecessaryConfirmation)
    );
    assert_eq!(
        PlanCost::new(ok(CurrencyCode::new("EUR")), 2, 101, 100),
        Err(PlanCostError::SpendingCeilingExceeded)
    );
    assert_eq!(
        PlanCost::new(ok(CurrencyCode::new("EUR")), 2, 0, 100),
        Err(PlanCostError::ZeroObservedPrice)
    );
}

#[test]
fn remote_state_is_not_implied_by_local_preparation() {
    let required = mutation().require_remote_check();
    for (state, expected) in [
        (RemoteState::NoChange, WorkflowError::NoChange),
        (RemoteState::Unsatisfied, WorkflowError::Precondition),
        (RemoteState::Unchecked, WorkflowError::Precondition),
    ] {
        let bound = ok(required.bind(prepared(required, b"body")));
        assert_eq!(
            bound
                .confirm(confirmation(
                    scope(),
                    Approval::Mutation,
                    state,
                    b"decision"
                ))
                .err(),
            Some(expected)
        );
    }
    let insecure = ok(EndpointIdentity::new(
        EndpointScheme::Http,
        "api.scaleway.com",
        443,
        "/",
    ));
    let alternate = ok(EndpointIdentity::new(
        EndpointScheme::Https,
        "api.scaleway.com",
        443,
        "/other",
    ));
    assert_eq!(
        WorkflowScope::new(insecure, value("project")),
        Err(WorkflowError::ScopeMismatch)
    );
    for wrong in [
        ok(WorkflowScope::organization(
            endpoint(),
            value("organization"),
        )),
        ok(WorkflowScope::new(endpoint(), value("project"))),
        scope().with_organization(value("other")),
        ok(WorkflowScope::new(endpoint(), value("other"))).with_organization(value("organization")),
        ok(WorkflowScope::new(alternate, value("project")))
            .with_organization(value("organization")),
    ] {
        let bound = ok(required.bind(prepared(required, b"body")));
        let approval = confirmation(wrong, Approval::Mutation, RemoteState::Satisfied, b"review");
        assert_eq!(
            bound.confirm(approval).err(),
            Some(WorkflowError::ScopeMismatch)
        );
    }
}

#[test]
fn replay_requires_source_eligibility_budget_and_snapshot() {
    let never = ok(OperationMetadata::new(
        OperationImpact::Mutation,
        RequestSemantics::NonIdempotent,
        RetryEligibility::Never,
        CostIntent::NoKnownCost,
        RequestIdPolicy::Discard,
    ));
    let invalid = OperationPolicy::new(
        mutation().service(),
        mutation().operation(),
        Method::Post,
        never,
    )
    .with_replay(ReplayPolicy::RecoverNotSent);
    assert_eq!(
        invalid.bind(prepared(invalid, b"body")).err(),
        Some(WorkflowError::ReplayForbidden)
    );
    let bounded = mutation().with_replay(ReplayPolicy::RecoverNotSent);
    let budget = ok(AttemptBudget::new(2));
    let nonreplayable = prepare(bounded, b"body", prepared(bounded, b"").service())
        .with_operation_id(bounded.operation());
    for (policy, prepared, replay) in [
        (
            mutation(),
            prepared(mutation(), b""),
            Replay::NotSent(budget),
        ),
        (
            bounded,
            prepared(bounded, b""),
            Replay::NotSent(ok(AttemptBudget::new(1))),
        ),
        (
            bounded,
            prepared(bounded, b""),
            Replay::Reconciled(budget, key(&[1; 16])),
        ),
        (bounded, nonreplayable, Replay::NotSent(budget)),
    ] {
        let bound = ok(policy.bind(prepared));
        assert_eq!(
            bound
                .confirm(intent(Approval::Mutation).with_replay(replay))
                .err(),
            Some(WorkflowError::ReplayForbidden)
        );
    }
}

#[test]
fn mismatched_body_context_operation_or_price_cannot_be_substituted() {
    let policy = policy(OperationImpact::Destructive, CostIntent::MayIncurCost);
    let alternate = OperationPolicy::new(
        policy.service(),
        operation_id!("different_operation"),
        policy.method(),
        policy.metadata(),
    );
    let approval = || Approval::BillableDestructive(cost());
    let other_cost = ok(PlanCost::new(ok(CurrencyCode::new("EUR")), 2, 100, 121));
    let mut storage = [0; 2048];
    let mut original = plan(policy, b"exact", intent(approval()), &mut storage);
    let mut permit = ok(original.authorize(time(10)));
    for (policy, body, intent) in [
        (policy, b"other".as_slice(), intent(approval())),
        (
            policy,
            b"exact",
            confirmation(scope(), approval(), RemoteState::Satisfied, b"review-2"),
        ),
        (alternate, b"exact", intent(approval())),
        (
            policy,
            b"exact",
            intent(Approval::BillableDestructive(other_cost)),
        ),
    ] {
        let mut candidate = [0; 2048];
        let candidate = plan(policy, body, intent, &mut candidate);
        assert_eq!(
            permit.begin_for(&candidate, time(11)).err(),
            Some(ExecutionPermitError::FingerprintMismatch)
        );
        assert_eq!(permit.state(), PermitState::Ready);
    }
    let mut candidate = [0; 2048];
    let matching = plan(policy, b"exact", intent(approval()), &mut candidate);
    drop(ok(permit.begin_for(&matching, time(12))));
    assert_eq!(permit.state(), PermitState::PendingReconciliation);
    assert_eq!(
        permit.delivery(),
        Delivery::Failed(DeliveryPhase::PossiblySent)
    );
}

#[test]
fn invalid_issuance_and_clock_rollback_never_restore_authority() {
    let mut storage = [1; 2048];
    for (at, error) in [
        (9, ExecutionPermitError::NotYetValid),
        (20, ExecutionPermitError::Expired),
    ] {
        let mut reviewed = plan(
            mutation(),
            b"payload",
            intent(Approval::Mutation),
            &mut storage,
        );
        assert_eq!(reviewed.authorize(time(at)).err(), Some(error));
        assert_eq!(
            reviewed.authorize(time(11)).err(),
            Some(ExecutionPermitError::AuthorityAlreadyMinted)
        );
    }
    let mut reviewed = plan(
        mutation(),
        b"payload",
        intent(Approval::Mutation),
        &mut storage,
    );
    let mut permit = ok(reviewed.authorize(time(12)));
    assert_eq!(
        permit.begin(time(11)).err(),
        Some(ExecutionPermitError::ClockRollback)
    );
    assert_eq!(permit.state(), PermitState::Spent);
    assert_eq!(
        permit.begin(time(13)).err(),
        Some(ExecutionPermitError::Spent)
    );
}

struct UnavailableHasher;

impl FingerprintHasher for UnavailableHasher {
    type Error = ();

    fn algorithm(&self) -> DigestAlgorithm {
        DigestAlgorithm::Sha256
    }

    fn digest(&self, input: &[u8], output: &mut [u8]) -> Result<usize, ()> {
        assert!(input.windows(7).any(|bytes| bytes == b"payload"));
        output.fill(2);
        Err(())
    }
}

#[test]
fn sensitive_plans_and_failed_digest_cleanup() {
    let review = |prepared| ok(ok(mutation().bind(prepared)).confirm(intent(Approval::Mutation)));
    let prepared = prepared(mutation(), b"payload");
    let mut scratch = [7; 2048];
    let mut output = [7; 32];
    assert!(matches!(
        review(prepared).exact(&mut output),
        Err(PlanFingerprintBuildError::OutputTooSmall)
    ));
    assert_eq!(output, [0; 32]);
    assert!(matches!(
        review(prepared.with_required_authorization_evidence()).digest(
            &mut scratch,
            &mut output,
            &UnavailableHasher
        ),
        Err(PlanFingerprintBuildError::AuthorizationEvidenceRequired)
    ));
    let sensitive = prepared.with_sensitive_body();
    assert!(matches!(
        review(sensitive).exact(&mut scratch),
        Err(PlanFingerprintBuildError::SensitiveBodyRequiresDigest)
    ));
    assert_eq!(scratch, [0; 2048]);
    output.fill(5);
    assert!(matches!(
        review(sensitive).digest(&mut scratch, &mut output, &UnavailableHasher),
        Err(PlanFingerprintBuildError::Hasher(()))
    ));
    assert!(scratch.iter().chain(&output).all(|b| *b == 0));
}

#[test]
fn matching_wire_bytes_do_not_mask_changed_non_wire_policies() {
    let descriptor = mutation();
    let request = prepared(descriptor, b"body");
    let auth = request.authentication_policy();
    let response = request.response_policy();
    let raw = request.raw_response_policy();
    let alternate_auth = AuthenticationScopePolicy::new(
        auth.provider_requirement(),
        auth.service_requirement(),
        auth.endpoint_requirement(),
        ScopeRequirement::Required(value("other-audience")),
        auth.account_requirement(),
        auth.tenant_requirement(),
    );
    let alternate_response = ok(ResponsePolicy::new(
        &[StatusCode::OK],
        ContentTypePolicy::Required(&[MediaType::JSON]),
        ResponseBodyPolicy::Required,
        96,
    ));
    let alternate_raw = ok(RawResponsePolicy::new(
        128,
        64,
        ResponseMediaPolicy::Required(&[MediaType::JSON]),
        ResponseMediaPolicy::Required(&[MediaType::JSON]),
        &[],
        0,
    ));
    let rebuild = |authentication, response, raw| {
        ok(PreparedRequest::new(
            request.transport_request(),
            request.service(),
            request.metadata(),
            response,
            authentication,
            raw,
            request.body_sensitivity(),
        ))
        .with_operation_id(descriptor.operation())
        .with_replayable_body()
    };
    let mut storage = [0; 2048];
    let mut original = plan(
        descriptor,
        b"body",
        intent(Approval::Mutation),
        &mut storage,
    );
    let mut permit = ok(original.authorize(time(10)));
    let plain =
        prepare(descriptor, b"body", request.service()).with_operation_id(descriptor.operation());
    for (candidate, state) in [
        (
            rebuild(alternate_auth, response, raw),
            RemoteState::Satisfied,
        ),
        (
            rebuild(auth, alternate_response, raw),
            RemoteState::Satisfied,
        ),
        (
            rebuild(auth, response, alternate_raw),
            RemoteState::Satisfied,
        ),
        (plain, RemoteState::Satisfied),
        (request, RemoteState::Unchecked),
    ] {
        let mut bytes = [0; 2048];
        let caller = confirmation(scope(), Approval::Mutation, state, b"review-1");
        let review = ok(ok(descriptor.bind(candidate)).confirm(caller));
        let plan = ok(review.exact(&mut bytes));
        assert_eq!(
            permit.begin_for(&plan, time(11)).err(),
            Some(ExecutionPermitError::FingerprintMismatch)
        );
        assert_eq!(permit.state(), PermitState::Ready);
    }
}
