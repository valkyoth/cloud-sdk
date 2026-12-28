use super::super::super::{
    billing::{
        v2::{api::*, electronic_billing::*},
        v2beta1::api::{DownloadInvoice, RedeemCoupon},
    },
    partner::v1::api::LockOrganization,
};
use super::*;
use crate::control::execute::Delivery;

// These are checked HTTP successes after a mutation, not failed prepares.
// Reconciliation is still required: a decode failure does not undo delivery.
fn rejected_write<O: Operation>(
    cx: Case<'_>,
    request: Record<'_, O>,
    method: Method,
    path: &str,
    payload: Option<&str>,
    response: &str,
) {
    let headers: &[RequestHeader<'_>] = if payload.is_some() {
        &[
            RequestHeader::accept(MediaType::JSON),
            RequestHeader::content_type(ContentType::JSON),
        ]
    } else {
        &[RequestHeader::accept(MediaType::JSON)]
    };
    let expected = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
        .with_body(payload.unwrap_or_default().as_bytes())
        .with_headers(ok(RequestHeaders::new(headers)));
    let received = ResponseFixture::success(ok(FixtureBody::new(response.as_bytes())))
        .with_content_type("application/json");
    let cases = [MockExchange::new(expected, received)];
    for mode in 0..3 {
        let client = cx.client::<O>(&cases);
        let prepared = ok(client.prepare(&request, cx.intent));
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
        let mut handle = ok(plan.authorize(CLOCK()));
        let mut body = [0; 4096];
        let mut headers = [0; 1024];
        let result = match mode {
            0 => handle.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers),
            1 => send(handle.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
            _ => ready(handle.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
        };
        assert!(matches!(result, Err(CallError::Decode(_))), "{}", O::ID);
        assert!(client.transport.is_complete());
        assert_eq!(handle.delivery(), Delivery::Checked);
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
    }
}

#[test]
fn remote_success_does_not_authorize_an_unexpected_billing_change() -> Result<()> {
    let cx = Case {
        intent: financial().intent.experimental(),
        ..financial()
    };
    rejected_write(
        cx,
        CreateBudget::request(ORG, 99, true)?,
        Method::Post,
        "/billing/v2/budgets",
        Some(&format!(
            r#"{{"organization_id":"{ORG}","consumption_limit":99,"enabled":true}}"#
        )),
        &format!(
            r#"{{"id":"{ID}","organization_id":"{ORG}","consumption_limit":{EUR},"enabled":true}}"#
        ),
    );
    rejected_write(
        target(cx, ID),
        UpdateBudgetAlert::request(ID, 70)?,
        Method::Patch,
        &format!("/billing/v2/budget-alerts/{ID}"),
        Some(r#"{"threshold":70}"#),
        &format!(r#"{{"id":"{ID}","threshold":80}}"#),
    );
    rejected_write(
        target(cx, ID),
        CreateBudgetAlertNotification::request(ID)?.with(
            CreateBudgetAlertNotification::EMAIL_ADDRESSES,
            &["one@example.org"],
        )?,
        Method::Post,
        "/billing/v2/budget-alert-notifications",
        Some(&format!(
            r#"{{"budget_alert_id":"{ID}","email_addresses":["one@example.org"]}}"#
        )),
        r#"{"id":"notice","type":"email","recipients":["someone-else@example.org"]}"#,
    );
    let electronic = Case {
        intent: cx
            .intent
            .electronic_billing(owner())
            .accept_commercial_terms(),
        ..cx
    };
    rejected_write(
        electronic,
        CreateElectronicAddress::request(ORG, "route")?,
        Method::Post,
        "/billing/v2/electronic-address",
        Some(&format!(r#"{{"organization_id":"{ORG}","value":"route"}}"#)),
        &format!(r#"{{"id":"{ID}","organization_id":"{ORG}","value":"different"}}"#),
    );
    Ok(())
}

#[test]
fn coupon_and_lock_require_the_right_customer_and_state() -> Result<()> {
    let coupon = Case {
        intent: financial()
            .intent
            .redeem_coupon(owner(), "fixture")
            .accept_commercial_terms(),
        ..financial()
    };
    rejected_write(
        coupon,
        RedeemCoupon::request(ORG, "fixture")?,
        Method::Post,
        &format!("/billing/v2beta1/redeem-coupon?organization_id={ORG}&code=fixture"),
        None,
        &format!(r#"{{"id":"discount-1","organization_id":"{OTHER}"}}"#),
    );
    let partner = Case {
        intent: Intent::default()
            .sensitive()
            .partner_access(ok(OrganizationId::new(ID)), Some(owner()))
            .accept_commercial_terms(),
        ..Case::default()
    };
    rejected_write(
        partner,
        LockOrganization::request(ORG)?,
        Method::Post,
        &format!("/partner/v1/organizations/{ORG}/lock"),
        Some("{}"),
        &format!(r#"{{"id":"{ORG}","status":"locked","locked_by":"scaleway"}}"#),
    );
    Ok(())
}

#[test]
fn invoice_envelopes_have_bounded_filenames_and_encoded_content() -> Result<()> {
    let cx = target(financial(), ID);
    cx.rejects_body(
        &DownloadInvoice::request(ID)?,
        &format!("/billing/v2beta1/invoices/{ID}/download"),
        &format!(
            r#"{{"name":"{}","content_type":"application/pdf","content":"YQ=="}}"#,
            "x".repeat(256)
        ),
    );
    let large = format!(
        r#"{{"name":"a.pdf","content_type":"application/pdf","content":"{}"}}"#,
        "AAAA".repeat(262_145)
    );
    let decoded =
        crate::wire::json::decode(large.as_bytes(), crate::control::execute::MAX_BODY_BYTES);
    assert_eq!(
        decoded.err().map(ContractError::from),
        Some(ContractError::Limit)
    );
    Ok(())
}
