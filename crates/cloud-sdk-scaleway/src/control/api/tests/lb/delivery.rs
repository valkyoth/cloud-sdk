//! Dispatch and reconciliation never infer application success from HTTP status.
use super::*;
use crate::control::execute::{Delivery, Resolution};
use cloud_sdk::transport::{DeliveryClassified, DeliveryPhase};

#[test]
fn resize_requires_both_fresh_state_and_the_billable_destructive_decision() -> Result<()> {
    let req = MigrateLb::request(LB, "LB-M")?;
    let cx = approved(review(&req, LbChange::Resize));
    let client = cx.client::<MigrateLb>(&[]);
    let prepared = client.prepare(&req, cx.intent)?;
    for risk in [
        Risk::Read,
        Risk::Mutation,
        Risk::Destructive,
        Risk::BillableMutation,
    ] {
        assert!(
            prepared
                .review(decision(risk), &mut PlanStorage::new())
                .is_err()
        );
    }
    for remote in [
        RemoteState::Unchecked,
        RemoteState::Unsatisfied,
        RemoteState::NoChange,
    ] {
        let Decision::Confirm {
            approval,
            context,
            validity,
            ..
        } = decision(Risk::BillableDestructive)
        else {
            return Err(ContractError::Intent);
        };
        let confirmation = Decision::Confirm {
            approval,
            context,
            validity,
            remote,
        };
        assert!(
            prepared
                .review(confirmation, &mut PlanStorage::new())
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn cancelled_delete_requires_reconciliation_and_a_new_review_to_retry() -> Result<()> {
    let req = DeleteLb::request(LB, true)?;
    let cx = approved(review(&req, LbChange::DeleteReleasingIps));
    let client = cx.client::<DeleteLb>(&[]);
    let prepared = client.prepare(&req, cx.intent)?;
    for local in [false, true] {
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(Risk::Destructive), &mut storage));
        let mut run = ok(plan.authorize(CLOCK()));
        let mut body = [1; 64];
        let mut headers = [1; 128];
        if local {
            drop(run.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        } else {
            drop(run.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        }
        assert_eq!(
            run.delivery(),
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        // Simulate an independent observation: the balancer is gone but the IP remains.
        ok(run.reconcile(Resolution::Partial));
        assert_eq!(run.delivery(), Delivery::Reconciled(Resolution::Partial));
        assert!(run.reconcile(Resolution::Applied).is_err());
        assert!(
            run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
        assert!(plan.authorize(CLOCK()).is_err());
    }
    Ok(())
}

// The independent positive fixtures assert the exact bytes separately. Here
// exercise a failed typed decode *after* a completed and spent HTTP attempt.
fn rejected<O: Operation>(request: &Record<'_, O>, effect: LbChange, bad: &str) -> Result<()> {
    let cx = approved(review(request, effect));
    let origin = cx.client::<O>(&[]);
    let prepared = origin.prepare(request, cx.intent)?;
    prepared.inspect(|method, path, input| {
        let headers = [
            RequestHeader::accept(MediaType::JSON),
            RequestHeader::content_type(ContentType::JSON),
        ];
        let expected = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
            .with_body(input.unwrap_or_default())
            .with_headers(ok(RequestHeaders::new(&headers)));
        let fixture = ResponseFixture::success(ok(FixtureBody::new(bad.as_bytes())))
            .with_content_type("application/json");
        let exchanges = [MockExchange::new(expected, fixture)];
        let client = cx.client::<O>(&exchanges);
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
        let mut run = ok(plan.authorize(CLOCK()));
        let mut body = [1; 4096];
        let mut headers = [1; 1024];
        let Err(error) = run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
        else {
            unreachable!("unexpected accepted write response: {}", O::ID);
        };
        assert!(matches!(error, CallError::Decode(_)), "{}", O::ID);
        assert_eq!(error.delivery_phase(), DeliveryPhase::ResponseStarted);
        assert_eq!(run.delivery(), Delivery::Checked);
        assert!(!format!("{error:?}").contains("PRIVATE KEY"));
        assert!(client.transport.is_complete());
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        assert!(
            run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
    })
}

#[test]
fn reject_observed_widening_and_different_targets() -> Result<()> {
    let req = CreateFrontend::request(LB, "web", 443, BACK)?
        .with(CreateFrontend::CERTIFICATE_IDS, &[CERT])?;
    for response in [
        frontend().replace("443", "80"),
        frontend().replace(CERT, NET),
        frontend().replace(BACK, SUB),
        frontend().replace(LB, IP),
    ] {
        rejected(&req, LbChange::Add, &response)?;
    }
    rejected(
        &SetBackendServers::request(BACK, &["192.0.2.1"])?,
        LbChange::Replace,
        &backend(),
    )?;
    rejected(
        &RemoveBackendServers::request(BACK, &["192.0.2.1"])?,
        LbChange::Remove,
        &backend(),
    )?;
    rejected(
        &SetAcls::request(FRONT, &[])?,
        LbChange::Clear,
        &page("acls", &acl()),
    )?;
    rejected(
        &CreateIp::request()?.with(CreateIp::PROJECT_ID, PROJECT)?,
        LbChange::Provision,
        &ip(),
    )?;
    rejected(&SubscribeToLb::request(LB, SUB)?, LbChange::Notify, &lb())?;
    rejected(
        &MigrateLb::request(LB, "LB-XL")?,
        LbChange::Resize,
        &lb().replace(r#""status""#, r#""type":"LB-S","status""#),
    )?;
    Ok(())
}

#[test]
fn issued_certificate_never_echoes_a_key_or_crosses_parents() -> Result<()> {
    let custom = CreateCertificateRequestCustomCertificate::object(material::CHAIN)?;
    let req = CreateCertificate::request(LB, "site")?
        .with(CreateCertificate::CUSTOM_CERTIFICATE, &custom)?;
    let response = certificate().replace("letsencrypt", "custom");
    for invalid in [
        certificate(),
        response.replace(LB, NET),
        response.replace(
            r#""status""#,
            r#""extra":"-----BEGIN PRIVATE KEY-----","status""#,
        ),
    ] {
        rejected(&req, LbChange::Import, &invalid)?;
    }
    Ok(())
}

#[test]
fn no_unplanned_public_addresses_or_certificate_substitution() -> Result<()> {
    let private = CreateLb::request("edge", false, "LB-S")?.with(CreateLb::PROJECT_ID, PROJECT)?;
    let unexpected = lb().replace(
        r#""status""#,
        &format!(r#""type":"LB-S","ip":[{}],"status""#, ip()),
    );
    rejected(&private, LbChange::Provision, &unexpected)?;
    rejected(
        &private,
        LbChange::Provision,
        &unexpected.replace("ready", "pending"),
    )?;
    rejected(
        &private,
        LbChange::Provision,
        &unexpected.replace(r#""ip""#, r#""ipam_ips""#),
    )?;
    let old = CreateFrontend::request(LB, "web", 443, BACK)?
        .with(CreateFrontend::CERTIFICATE_ID, CERT)?;
    rejected(
        &old,
        LbChange::Add,
        &frontend().replace(
            r#""certificate_ids""#,
            &format!(
                r#""certificate":{},"certificate_ids""#,
                certificate().replace(CERT, NET)
            ),
        ),
    )?;
    Ok(())
}
