use super::*;
use crate::control::execute::{Delivery, Resolution};

#[test]
fn no_blanket_cost_approval_or_reuse_of_an_abandoned_send() -> Result<()> {
    let source = read_domain("checked")?;
    let env = envelope();
    let review = EmailReview::Send {
        domain: &source,
        envelope: &env,
    };
    let case = approved(&review);
    let from = address(FROM)?;
    let to = address(TO)?;
    let recipients = [&to];
    let request = CreateEmail::request(&from, &recipients, SUBJECT, PROJECT)?
        .with(CreateEmail::TEXT, "receipt")?;
    assert_eq!(format!("{request:?}"), "Record([redacted])");
    assert_eq!(CreateEmail::RISK, Risk::BillableDestructive);
    let client = case.client::<CreateEmail>(&[]);
    let prepared = client.prepare(&request, case.intent)?;
    let mut storage = PlanStorage::new();
    for wrong in [
        Risk::Read,
        Risk::Mutation,
        Risk::BillableRead,
        Risk::Destructive,
        Risk::BillableMutation,
    ] {
        assert!(prepared.review(decision(wrong), &mut storage).is_err());
    }
    for state in [
        RemoteState::NoChange,
        RemoteState::Unsatisfied,
        RemoteState::Unchecked,
    ] {
        let mut wrong = decision(CreateEmail::RISK);
        let Decision::Confirm { remote, .. } = &mut wrong else {
            return Err(ContractError::Intent);
        };
        *remote = state;
        assert!(prepared.review(wrong, &mut storage).is_err());
    }
    for local in [true, false] {
        let mut plan = ok(prepared.review(decision(CreateEmail::RISK), &mut storage));
        {
            let mut dispatch = ok(plan.authorize(CLOCK()));
            let mut body = [1; 1024];
            let mut headers = [1; 256];
            if local {
                drop(dispatch.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers));
            } else {
                drop(dispatch.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers));
            }
            assert!(body.iter().chain(&headers).all(|n| *n == 0));
            assert_eq!(
                dispatch.delivery(),
                Delivery::Failed(DeliveryPhase::PossiblySent)
            );
            ok(dispatch.reconcile(Resolution::NotApplied));
            assert_eq!(
                dispatch.delivery(),
                Delivery::Reconciled(Resolution::NotApplied)
            );
            assert!(
                dispatch
                    .execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                    .is_err()
            );
        }
        assert!(plan.authorize(CLOCK()).is_err());
    }
    assert!(client.transport.is_complete());
    Ok(())
}

#[test]
fn an_http_success_cannot_hide_missing_duplicate_or_substituted_recipients() -> Result<()> {
    let domain = read_domain("checked")?;
    let env = Envelope {
        cc: &[CC],
        ..envelope()
    };
    let review = EmailReview::Send {
        domain: &domain,
        envelope: &env,
    };
    let case = approved(&review);
    let from = address(FROM)?;
    let to = address(TO)?;
    let cc = address(CC)?;
    let recipients = [&to];
    let copies = [&cc];
    let req = CreateEmail::request(&from, &recipients, SUBJECT, PROJECT)?
        .with(CreateEmail::TEXT, "receipt")?
        .with(CreateEmail::CC, &copies)?;
    let path = format!("{BASE}/emails");
    let payload = format!(
        r#"{{"from":{{"email":"{FROM}"}},"to":[{{"email":"{TO}"}}],"cc":[{{"email":"{CC}"}}],"subject":"{SUBJECT}","text":"receipt","project_id":"{PROJECT}"}}"#
    );
    let first = message(EMAIL, TO, "to", "new");
    let next = message(OTHER, CC, "cc", "new");
    let both = format!(r#"{{"emails":[{first},{next}]}}"#);
    for bad in [
        format!(r#"{{"emails":[{first}]}}"#),
        both.replace(OTHER, EMAIL),
        both.replace(CC, TO),
        both.replace(CC, BCC),
        both.replace(PROJECT, ORG),
        both.replace(FROM, CC),
        both.replace(SUBJECT, "another"),
        both.replace(r#""cc""#, r#""bcc""#),
        r#"{"emails":null}"#.into(),
        r#"{"emails":[]}"#.into(),
    ] {
        rejected(case, &req, Method::Post, &path, Some(&payload), &bad)?;
    }
    Ok(())
}

#[test]
fn quota_response_keeps_pii_private_and_spends_the_attempt() -> Result<()> {
    let source = read_domain("checked")?;
    let env = envelope();
    let review = EmailReview::Send {
        domain: &source,
        envelope: &env,
    };
    let from = address(FROM)?;
    let to = address(TO)?;
    let payload = format!(
        r#"{{"from":{{"email":"{FROM}"}},"to":[{{"email":"{TO}"}}],"subject":"{SUBJECT}","text":"receipt","project_id":"{PROJECT}"}}"#
    );
    failed(
        approved(&review),
        &CreateEmail::request(&from, &[&to], SUBJECT, PROJECT)?
            .with(CreateEmail::TEXT, "receipt")?,
        Method::Post,
        &format!("{BASE}/emails"),
        Some(&payload),
        &format!(
            r#"{{"type":"quotas_exceeded","message":"quota for {TO}","details":[{{"resource":"emails","quota":10,"current":11}}]}}"#
        ),
        Some(StatusCode::TOO_MANY_REQUESTS),
    )
}
