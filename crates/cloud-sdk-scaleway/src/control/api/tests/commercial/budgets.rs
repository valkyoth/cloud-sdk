use super::super::super::billing::v2::{api::*, electronic_billing::*};
use super::*;

fn sdk() -> Case<'static> {
    let cx = financial();
    Case {
        intent: cx.intent.experimental(),
        ..cx
    }
}

fn reviewed() -> Case<'static> {
    let cx = sdk();
    Case {
        intent: cx.intent.budget_review(owner(), name(ID), 1),
        ..cx
    }
}

fn electronic() -> Case<'static> {
    let cx = sdk();
    Case {
        intent: cx
            .intent
            .electronic_billing(owner())
            .accept_commercial_terms(),
        ..cx
    }
}

#[test]
fn budget_crud_preserves_whole_units_and_explicit_false() -> Result<()> {
    let cx = reviewed();
    let item = format!(
        r#"{{"id":"{ID}","organization_id":"{ORG}","consumption_limit":{EUR},"enabled":false,"alerts":[]}}"#
    );
    let list = ListBudgets::request()?
        .with(ListBudgets::ORGANIZATION_ID, ORG)?
        .with(ListBudgets::PAGE_SIZE, 1)?;
    let result = sdk().exchange(
        list,
        Method::Get,
        &format!("/billing/v2/budgets?organization_id={ORG}&page_size=1"),
        None,
        &format!(r#"{{"budgets":[{item}],"total_count":1}}"#),
    );
    assert_eq!(result.page().and_then(Page::total), Some(1));
    let _ = sdk().exchange(
        CreateBudget::request(ORG, 120, false)?,
        Method::Post,
        "/billing/v2/budgets",
        Some(&format!(
            r#"{{"organization_id":"{ORG}","consumption_limit":120,"enabled":false}}"#
        )),
        &item,
    );
    let path = format!("/billing/v2/budgets/{ID}");
    let _ = cx.exchange(GetBudget::request(ID)?, Method::Get, &path, None, &item);
    let _ = cx.exchange(
        UpdateBudget::request(ID)?.with(UpdateBudget::ENABLED, false)?,
        Method::Patch,
        &path,
        Some(r#"{"enabled":false}"#),
        &item,
    );
    let _ = cx.exchange(DeleteBudget::request(ID)?, Method::Delete, &path, None, "");
    Ok(())
}

#[test]
fn budget_alerts_and_nested_notification_channels() -> Result<()> {
    let cx = target(sdk(), OTHER);
    let alert = format!(r#"{{"id":"{OTHER}","threshold":80,"notifications":[]}}"#);
    let _ = reviewed().exchange(
        CreateBudgetAlert::request(ID, 80)?,
        Method::Post,
        "/billing/v2/budget-alerts",
        Some(&format!(r#"{{"budget_id":"{ID}","threshold":80}}"#)),
        &alert,
    );
    let path = format!("/billing/v2/budget-alerts/{OTHER}");
    let _ = cx.exchange(
        UpdateBudgetAlert::request(OTHER, 80)?,
        Method::Patch,
        &path,
        Some(r#"{"threshold":80}"#),
        &alert,
    );
    let request = CreateBudgetAlertNotification::request(OTHER)?.with(
        CreateBudgetAlertNotification::EMAIL_ADDRESSES,
        &["first@example.org", "second@example.org"],
    )?;
    let _ = cx.exchange(request, Method::Post, "/billing/v2/budget-alert-notifications",
        Some(&format!(r#"{{"budget_alert_id":"{OTHER}","email_addresses":["first@example.org","second@example.org"]}}"#)),
        r#"{"id":"notice","type":"email","recipients":["second@example.org","first@example.org"]}"#);
    let notify = target(sdk(), "notice");
    let url = "/billing/v2/budget-alert-notifications/notice";
    let _ = notify.exchange(
        UpdateBudgetAlertNotification::request("notice")?.with(
            UpdateBudgetAlertNotification::WEBHOOK_URLS,
            &["https://example.org/hook"],
        )?,
        Method::Patch,
        url,
        Some(r#"{"webhook_urls":["https://example.org/hook"]}"#),
        r#"{"id":"notice","type":"webhook","recipients":["https://example.org/hook"]}"#,
    );
    let _ = notify.exchange(
        DeleteBudgetAlertNotification::request("notice")?,
        Method::Delete,
        url,
        None,
        "",
    );
    let _ = cx.exchange(
        DeleteBudgetAlert::request(OTHER)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn electronic_billing_is_separate_and_checks_effective_instants() -> Result<()> {
    let cx = target(electronic(), ID);
    let path = format!("/billing/v2/electronic-address/{ID}");
    let item = format!(
        r#"{{"id":"{ID}","organization_id":"{ORG}","value":"routing-id","starts_at":"2026-03-01T00:00:00Z","stops_at":"2027-01-01T00:00:00Z"}}"#
    );
    let _ = electronic().exchange(ListElectronicAddresses::request(ORG)?
        .with(ListElectronicAddresses::PAGE,1)?
        .with(ListElectronicAddresses::ORDER_BY,"starts_at_asc")?
        .with(ListElectronicAddresses::STARTS_AFTER,"2026-03-01T00:00:00Z")?,Method::Get,
        &format!("/billing/v2/electronic-address?page=1&order_by=starts_at_asc&organization_id={ORG}&starts_after=2026-03-01T00%3A00%3A00Z"), None,
        &format!(r#"{{"electronic_addresses":[{item}],"total_count":1}}"#));
    let _ = electronic().exchange(CreateElectronicAddress::request(ORG,"routing-id")?
        .with(CreateElectronicAddress::STARTS_AT,"2026-03-01T01:00:00+01:00")?,
        Method::Post,"/billing/v2/electronic-address",
        Some(&format!(r#"{{"organization_id":"{ORG}","value":"routing-id","starts_at":"2026-03-01T01:00:00+01:00"}}"#)), &item);
    let _ = cx.exchange(
        GetElectronicAddress::request(ID)?,
        Method::Get,
        &path,
        None,
        &item,
    );
    let _ = cx.exchange(
        UpdateElectronicAddress::request(ID)?
            .with(UpdateElectronicAddress::STOPS_AT, "2027-01-01T00:00:00Z")?,
        Method::Patch,
        &path,
        Some(r#"{"stops_at":"2027-01-01T00:00:00Z"}"#),
        &item,
    );
    let _ = cx.exchange(
        DeleteElectronicAddress::request(ID)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn no_silent_sdk_opt_in_empty_patch_or_unverified_cascade() -> Result<()> {
    let list = ListBudgets::request()?.with(ListBudgets::ORGANIZATION_ID, ORG)?;
    financial().rejects(&list, ContractError::Intent);
    let no_currency = Case {
        intent: Intent::default().experimental().sensitive(),
        ..Case::default()
    };
    no_currency.rejects(&list, ContractError::Intent);
    sdk().rejects(&ListBudgets::request()?, ContractError::Scope);
    sdk().rejects(&CreateBudget::request(ORG, 0, true)?, ContractError::Value);
    sdk().rejects(
        &CreateBudget::request(OTHER, 2, true)?,
        ContractError::Scope,
    );
    reviewed().rejects(&UpdateBudget::request(ID)?, ContractError::Missing);
    target(sdk(), ID).rejects(&DeleteBudget::request(ID)?, ContractError::Intent);
    reviewed().rejects(&DeleteBudget::request(OTHER)?, ContractError::Scope);
    reviewed().rejects(&DeleteBudgetAlert::request(ID)?, ContractError::Intent);
    target(target(reviewed(), OTHER), ID)
        .rejects(&DeleteBudget::request(ID)?, ContractError::Intent);
    let full = Case {
        intent: sdk().intent.budget_review(owner(), name(ID), 10),
        ..sdk()
    };
    full.rejects(&CreateBudgetAlert::request(ID, 80)?, ContractError::Limit);
    reviewed().rejects(&CreateBudgetAlert::request(ID, 0)?, ContractError::Value);
    sdk().rejects(
        &ListElectronicAddresses::request(ORG)?,
        ContractError::Intent,
    );
    let read = Case {
        intent: sdk().intent.electronic_billing(owner()),
        ..sdk()
    };
    read.rejects(
        &CreateElectronicAddress::request(ORG, "address")?,
        ContractError::Intent,
    );
    electronic().rejects(
        &CreateElectronicAddress::request(ORG, "address")?
            .with(CreateElectronicAddress::STARTS_AT, "2026-03-01T00:00:00Z")?
            .with(CreateElectronicAddress::STOPS_AT, "2026-02-28T00:00:00Z")?,
        ContractError::Combination,
    );
    Ok(())
}

#[test]
fn notification_recipient_checks_are_independent_of_fanout_choice() -> Result<()> {
    use CreateBudgetAlertNotification as Add;
    let cx = target(sdk(), ID);
    cx.rejects(&Add::request(ID)?, ContractError::Combination);
    cx.rejects(
        &Add::request(ID)?
            .with(Add::EMAIL_ADDRESSES, &["a@example.org"])?
            .with(Add::SMS_PHONE_NUMBERS, &["+12025550123"])?,
        ContractError::Combination,
    );
    cx.rejects(
        &Add::request(ID)?.with(Add::EMAIL_ADDRESSES, &[])?,
        ContractError::Missing,
    );
    cx.rejects(
        &Add::request(ID)?.with(Add::EMAIL_ADDRESSES, &["a@example.org"; 2])?,
        ContractError::Duplicate,
    );
    for url in [
        "http://example.org/hook",
        "https://user@example.org",
        "https://example.org/#a",
    ] {
        cx.rejects(
            &Add::request(ID)?.with(Add::WEBHOOK_URLS, &[url])?,
            ContractError::Value,
        );
    }
    cx.rejects(
        &Add::request(ID)?.with(Add::SMS_PHONE_NUMBERS, &["555"])?,
        ContractError::Value,
    );
    cx.rejects(
        &Add::request(ID)?.with(Add::EMAIL_ADDRESSES, &["a@@b"])?,
        ContractError::Value,
    );
    Ok(())
}

#[test]
fn nested_alerts_cannot_rebind_their_parent_or_organization() -> Result<()> {
    let cx = target(sdk(), ID);
    let path = format!("/billing/v2/budgets/{ID}");
    let notice =
        r#"{"id":"notice","budget_alert_id":"alert","type":"sms","recipients":["+12025550123"]}"#;
    let alert =
        format!(r#"{{"id":"alert","budget_id":"{ID}","threshold":80,"notifications":[{notice}]}}"#);
    let budget = format!(
        r#"{{"id":"{ID}","organization_id":"{ORG}","consumption_limit":{EUR},"enabled":true,"alerts":[{alert}]}}"#
    );
    for wrong in [
        budget.replace(ID, OTHER),
        budget.replace(
            r#""budget_alert_id":"alert""#,
            r#""budget_alert_id":"other""#,
        ),
        budget.replace(
            r#""budget_id""#,
            &format!(r#""organization_id":"{OTHER}","budget_id""#),
        ),
        budget.replace(&format!(r#""budget_id":"{ID}""#), r#""budget_id":"other""#),
    ] {
        cx.rejects_body(&GetBudget::request(ID)?, &path, &wrong);
    }
    let _ = cx.exchange(GetBudget::request(ID)?, Method::Get, &path, None, &budget);
    Ok(())
}

#[test]
fn budget_response_rejects_spliced_ids_and_fractional_limits() -> Result<()> {
    let cx = target(sdk(), ID);
    let path = format!("/billing/v2/budgets/{ID}");
    for (id, org, amount) in [
        (OTHER, ORG, EUR),
        (ID, OTHER, EUR),
        (ID, ORG, "null"),
        (ID, ORG, r#"{"currency_code":"USD","units":120,"nanos":0}"#),
        (ID, ORG, r#"{"currency_code":"EUR","units":120,"nanos":1}"#),
    ] {
        cx.rejects_body(&GetBudget::request(ID)?, &path,
            &format!(r#"{{"id":"{id}","organization_id":"{org}","consumption_limit":{amount},"enabled":true}}"#));
    }
    Ok(())
}
