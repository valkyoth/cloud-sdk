//! One reviewed attempt, including cancellations, throttling and bad replies.
use super::*;
use crate::control::execute::{Delivery, Resolution};
use cloud_sdk::rate_limit::{DelaySeconds, RetryAfter};
use cloud_sdk::transport::{DeliveryClassified, DeliveryPhase, HeaderSensitivity, ResponseHeaders};

fn confirm(approval: Approval, remote: RemoteState) -> Decision<'static> {
    Decision::Confirm {
        approval,
        remote,
        context: ok(PermitContext::new(b"renewal")),
        validity: ok(PermitValidity::new(
            PermitTimestamp::from_seconds(1),
            PermitTimestamp::from_seconds(10),
        )),
    }
}

#[test]
fn same_risk_is_not_the_same_price_or_remote_precondition() -> Result<()> {
    let domains = [NAME];
    let request = reg::RenewDomains::request(&domains, 2, false)?;
    let quotes = [DnsOffer::new(NAME, DnsChange::Renew, 100).years(1, 5)];
    let proof = priced(review(&request, DnsChange::Renew), &quotes);
    let case = approved(&proof);
    let client = case.client::<reg::RenewDomains>(&[]);
    let prepared = client.prepare(&request, case.intent)?;
    let copy = z::CloneDNSZone::request(NAME, SUB, true, PROJECT)?;
    let proof = review(&copy, DnsChange::Overwrite).evidence(zone_state());
    let case = approved(&proof);
    let client = case.client::<z::CloneDNSZone>(&[]);
    let clone = client.prepare(&copy, case.intent)?;
    for state in [
        RemoteState::Unchecked,
        RemoteState::Unsatisfied,
        RemoteState::NoChange,
    ] {
        let charge = ok(PlanCost::new(ok(CurrencyCode::new("EUR")), 2, 100, 120));
        assert!(
            prepared
                .review(
                    confirm(Approval::BillableMutation(charge), state),
                    &mut PlanStorage::new()
                )
                .is_err()
        );
        assert!(
            clone
                .review(confirm(Approval::Mutation, state), &mut PlanStorage::new())
                .is_err()
        );
    }
    for (currency, scale, amount, ceiling) in [
        ("USD", 2, 100, 120),
        ("EUR", 3, 100, 120),
        ("EUR", 2, 99, 120),
        ("EUR", 2, 100, 121),
    ] {
        let other = ok(PlanCost::new(
            ok(CurrencyCode::new(currency)),
            scale,
            amount,
            ceiling,
        ));
        assert!(
            prepared
                .review(
                    confirm(Approval::BillableMutation(other), RemoteState::Satisfied),
                    &mut PlanStorage::new()
                )
                .is_err()
        );
    }
    for risk in [
        Risk::BillableDestructive,
        Risk::Destructive,
        Risk::BillableRead,
        Risk::Mutation,
    ] {
        assert!(
            prepared
                .review(decision(risk), &mut PlanStorage::new())
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn renewal_429_preserves_retry_after_without_automatic_resubmission() -> Result<()> {
    let domains = [NAME];
    let request = reg::RenewDomains::request(&domains, 2, false)?;
    let quotes = [DnsOffer::new(NAME, DnsChange::Renew, 100).years(1, 5)];
    let proof = priced(review(&request, DnsChange::Renew), &quotes);
    let case = approved(&proof);
    let mut fields = [0; 128];
    let mut retained = ResponseHeaders::new(&mut fields);
    ok(retained.try_push("Retry-After", b"19", HeaderSensitivity::Sensitive));
    let headers = [
        RequestHeader::accept(MediaType::JSON),
        RequestHeader::content_type(ContentType::JSON),
    ];
    let expected = ExpectedRequest::new(
        Method::Post,
        ok(RequestTarget::new("/domain/v2beta1/renew-domains")),
    )
    .with_body(br#"{"domains":["example.test"],"duration_in_years":2,"force_late_renewal":false}"#)
    .with_headers(ok(RequestHeaders::new(&headers)));
    let body = ok(FixtureBody::new(
        br#"{"type":"quotas_exceeded","message":"fictional-value"}"#,
    ));
    let reply = ok(ResponseFixture::error(StatusCode::TOO_MANY_REQUESTS, body))
        .with_content_type("application/json")
        .with_headers(retained);
    let exchanges = [MockExchange::new(expected, reply)];
    for mode in 0..3 {
        let client = case.client::<reg::RenewDomains>(&exchanges);
        let prepared = client.prepare(&request, case.intent)?;
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(reg::RenewDomains::RISK), &mut storage));
        let mut attempt = ok(plan.authorize(CLOCK()));
        let mut body = [1; 1024];
        let mut fields = [1; 512];
        let result = match mode {
            0 => attempt.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut fields),
            1 => send(attempt.execute_async(&client, &CLOCK, WALL, &mut body, &mut fields)),
            _ => ready(attempt.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut fields)),
        };
        let Err(CallError::Execute(error)) = result else {
            return Err(ContractError::Value);
        };
        assert_eq!(error.status(), Some(StatusCode::TOO_MANY_REQUESTS));
        let provider = error.provider().ok_or(ContractError::Missing)?;
        assert_eq!(
            provider.retry_after(),
            Ok(Some(RetryAfter::Delay(DelaySeconds::new(19))))
        );
        assert!(!format!("{error:?}").contains(HELD));
        assert!(body.iter().chain(&fields).all(|b| *b == 0));
        assert_eq!(
            attempt.delivery(),
            Delivery::Failed(DeliveryPhase::ResponseStarted)
        );
        assert!(client.transport.is_complete());
        assert!(
            attempt
                .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut fields)
                .is_err()
        );
        assert!(plan.authorize(CLOCK()).is_err());
    }
    Ok(())
}

#[test]
fn cancellation_spends_the_permit_even_without_polling() -> Result<()> {
    let domains = [NAME];
    let request = reg::RenewDomains::request(&domains, 2, false)?;
    let quotes = [DnsOffer::new(NAME, DnsChange::Renew, 100).years(1, 5)];
    let proof = priced(review(&request, DnsChange::Renew), &quotes);
    let case = approved(&proof);
    let client = case.client::<reg::RenewDomains>(&[]);
    let prepared = client.prepare(&request, case.intent)?;
    for local in [true, false] {
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(reg::RenewDomains::RISK), &mut storage));
        let mut run = ok(plan.authorize(CLOCK()));
        let mut body = [1; 128];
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
        // Only after independent payment and per-domain observations.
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

// The independent positive fixtures assert the exact bytes separately.
pub(super) fn rejected<O: Operation>(
    request: &Record<'_, O>,
    evidence: &DnsReview<'_>,
    bad: &str,
) -> Result<()> {
    let cx = approved(evidence);
    let origin = cx.client::<O>(&[]);
    let prepared = origin.prepare(request, cx.intent)?;
    prepared.inspect(|method, path, input| {
        let headers = [
            RequestHeader::accept(MediaType::JSON),
            RequestHeader::content_type(ContentType::JSON),
        ];
        let expected = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
            .with_body(input.unwrap_or_default())
            .with_headers(ok(RequestHeaders::new(if input.is_some() {
                &headers
            } else {
                &headers[..1]
            })));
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
            unreachable!("unexpected accepted response: {}", O::ID);
        };
        assert!(matches!(error, CallError::Decode(_)), "{}", O::ID);
        assert_eq!(error.delivery_phase(), DeliveryPhase::ResponseStarted);
        assert_eq!(run.delivery(), Delivery::Checked);
        assert!(!format!("{error:?}").contains(HELD));
        assert!(client.transport.is_complete());
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        assert!(
            run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
    })
}

#[test]
fn malformed_or_substituted_order_is_not_a_failed_payment() -> Result<()> {
    let domains = [NAME];
    let request = reg::RenewDomains::request(&domains, 2, false)?;
    let quotes = [DnsOffer::new(NAME, DnsChange::Renew, 100).years(1, 5)];
    let proof = priced(review(&request, DnsChange::Renew), &quotes);
    for bad in [
        order().replace(NAME, SUB),
        order().replace(PROJECT, OTHER),
        order().replace(ORG, OTHER),
        order().replace(TASK, "not-a-task-id"),
        order().replace(NAME, r#"example.test","example.test"#),
        order().replace("created_at", r#"auth_code":"fictional-value","created_at"#),
        String::from("{}"),
        String::from("non-JSON"),
    ] {
        rejected(&request, &proof, &bad)?;
    }
    Ok(())
}
