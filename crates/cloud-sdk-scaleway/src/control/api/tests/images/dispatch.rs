use super::*;
use crate::control::execute::{Delivery, ExecuteError, PlanError, Resolution};
use crate::workflow::WorkflowError;
use cloud_sdk::{operation::ExecutionPermitError, transport::DeliveryPhase};

fn confirm<O: Operation>(cx: Case<'_>, request: Record<'_, O>, risk: Risk) {
    assert_eq!(O::RISK, risk);
    let client = cx.client::<O>(&[]);
    let prepared = ok(client.prepare(&request, cx.intent));
    let mut storage = PlanStorage::new();
    for incompatible in [
        Risk::Read,
        Risk::Mutation,
        Risk::Destructive,
        Risk::BillableMutation,
    ] {
        if incompatible != risk {
            assert!(
                prepared
                    .review(decision(incompatible), &mut storage)
                    .is_err()
            );
        }
    }
    for (state, expected) in [
        (RemoteState::Unchecked, WorkflowError::Precondition),
        (RemoteState::Unsatisfied, WorkflowError::Precondition),
        (RemoteState::NoChange, WorkflowError::NoChange),
    ] {
        let mut approval = decision(risk);
        if let Decision::Confirm { ref mut remote, .. } = approval {
            *remote = state;
        }
        assert!(
            matches!(prepared.review(approval,&mut storage),Err(PlanError::Workflow(error)) if error==expected)
        );
    }
}

#[test]
fn product_review_never_replaces_price_destruction_or_remote_checks() -> Result<()> {
    confirm(
        container(
            &paris(Target::Containers),
            Change::CreateNamespace {
                name: "demo",
                public: true,
                quota: SLOT,
            },
        ),
        cr::CreateNamespace::request("demo")?
            .with(cr::CreateNamespace::PROJECT_ID, PROJECT)?
            .with(cr::CreateNamespace::IS_PUBLIC, true)?,
        Risk::BillableMutation,
    );
    confirm(
        physical(
            &milan(Target::PhysicalRegistries),
            Change::Provision {
                name: "demo",
                key: None,
                quota: SLOT,
            },
        ),
        ar::CreateRegistry::request("demo", PROJECT)?,
        Risk::BillableMutation,
    );
    confirm(
        physical(
            &milan(Target::PhysicalRegistry(id(REG))),
            Change::Provision {
                name: "work",
                key: None,
                quota: SLOT,
            },
        ),
        ar::CreateNamespace::request("work", REG)?,
        Risk::BillableMutation,
    );
    confirm(
        container(&paris(image()), Change::Visibility(Visibility::Public)),
        cr::UpdateImage::request(IMAGE, "public")?,
        Risk::Mutation,
    );
    confirm(
        container(&paris(tag()), Change::DeleteTag { force: true }),
        cr::DeleteTag::request(TAG, true)?,
        Risk::Destructive,
    );
    confirm(
        physical(&milan(repository()), Change::DeleteArtifacts(&[ART, NEXT])),
        ar::DeleteArtifacts::request(&[ART, NEXT])?,
        Risk::Destructive,
    );
    Ok(())
}

#[test]
fn cancelled_batch_requires_reconciliation_and_cannot_replay() -> Result<()> {
    let binding = milan(repository());
    let cx = physical(&binding, Change::DeleteArtifacts(&[ART, NEXT]));
    let request = ar::DeleteArtifacts::request(&[ART, NEXT])?;
    let client = cx.client::<ar::DeleteArtifacts>(&[]);
    let prepared = client.prepare(&request, cx.intent)?;
    for local in [false, true] {
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(Risk::Destructive), &mut storage));
        let mut attempt = ok(plan.authorize(CLOCK()));
        let mut body = [1; 256];
        let mut headers = [1; 256];
        if local {
            drop(attempt.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        } else {
            drop(attempt.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        }
        assert_eq!(
            attempt.delivery(),
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        ok(attempt.reconcile(Resolution::Partial));
        assert_eq!(
            attempt.delivery(),
            Delivery::Reconciled(Resolution::Partial)
        );
        assert!(matches!(
            attempt.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers),
            Err(CallError::Execute(ExecuteError::Authorization(
                ExecutionPermitError::Spent
            )))
        ));
        assert!(plan.authorize(CLOCK()).is_err());
    }
    Ok(())
}

fn alternate<O: Operation>(
    cx: Case<'_>,
    request: Record<'_, O>,
    expected: ExpectedRequest<'_>,
    status: StatusCode,
    body: &str,
) {
    let mut fixture = ok(ResponseFixture::success_at(
        status,
        ok(FixtureBody::new(body.as_bytes())),
    ));
    if !body.is_empty() {
        fixture = fixture.with_content_type("application/json");
    }
    let cases = [MockExchange::new(expected, fixture)];
    let client = cx.client::<O>(&cases);
    let prepared = ok(client.prepare(&request, cx.intent));
    let mut storage = PlanStorage::new();
    let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
    let mut attempt = ok(plan.authorize(CLOCK()));
    let mut bytes = [0; 1024];
    let mut headers = [0; 1024];
    let result = attempt.execute_blocking(&client, &CLOCK, WALL, &mut bytes, &mut headers);
    assert!(client.transport.is_complete());
    if status == StatusCode::ACCEPTED {
        assert!(matches!(result,Err(CallError::Execute(error)) if error.is_pending()));
        assert_eq!(
            attempt.delivery(),
            Delivery::Failed(DeliveryPhase::ResponseStarted)
        );
        ok(attempt.reconcile(Resolution::Applied));
    } else {
        let result = ok(result);
        assert_eq!(result.metadata().status, status);
        assert_eq!(result.data().is_err(), body.is_empty());
    }
}

#[test]
fn wildcard_contracts_preserve_nondefault_final_status_and_pending_reconciliation() -> Result<()> {
    let headers = [
        RequestHeader::accept(MediaType::JSON),
        RequestHeader::content_type(ContentType::JSON),
    ];
    let path = format!("{AR}/artifacts/{ART}/tags");
    let expected = ExpectedRequest::new(Method::Post, ok(RequestTarget::new(&path)))
        .with_headers(ok(RequestHeaders::new(&headers)))
        .with_body(br#"{"name":"new"}"#);
    alternate(
        physical(
            &milan(artifact()),
            Change::CreateTag {
                name: "new",
                quota: SLOT,
            },
        ),
        ar::CreateArtifactTag::request(ART, "new")?,
        expected,
        StatusCode::CREATED,
        &artifact_item(r#"["new"]"#),
    );
    let headers = [RequestHeader::accept(MediaType::JSON)];
    let path = format!("{AR}/artifacts?artifact_ids={ART}");
    let expected = ExpectedRequest::new(Method::Delete, ok(RequestTarget::new(&path)))
        .with_headers(ok(RequestHeaders::new(&headers)));
    for status in [StatusCode::OK, StatusCode::ACCEPTED] {
        alternate(
            physical(&milan(repository()), Change::DeleteArtifacts(&[ART])),
            ar::DeleteArtifacts::request(&[ART])?,
            expected,
            status,
            "",
        );
    }
    Ok(())
}
