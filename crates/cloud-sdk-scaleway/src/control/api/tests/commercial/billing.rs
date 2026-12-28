use super::super::super::billing::v2beta1::{api::*, fin_ops::ListCharges};
use super::*;

#[test]
fn prepared_read_retains_its_independent_currency_through_decode() -> Result<()> {
    let path = format!("/billing/v2beta1/invoices/{ID}");
    let item = format!(
        r#"{{"id":"{ID}","organization_id":"{ORG}","type":"credit_note","total_taxed":{EUR}}}"#
    );
    let dollars = item.replace("EUR", "USD");
    let eur = financial();
    let usd = Case {
        intent: eur
            .intent
            .invoice_currency(owner(), ok(CurrencyCode::new("USD"))),
        ..eur
    };
    for (cx, good, bad) in [(eur, &item, &dollars), (usd, &dollars, &item)] {
        let account = target(cx, ID);
        account.rejects_body(&GetInvoice::request(ID)?, &path, bad);
        let _ = account.exchange(GetInvoice::request(ID)?, Method::Get, &path, None, good);
    }
    Ok(())
}

#[test]
fn invoices_and_lines_preserve_exact_money_and_parent() -> Result<()> {
    let cx = target(financial(), ID);
    let credit = r#"{"currency_code":"EUR","units":"-9007199254740993","nanos":-2}"#;
    let item = format!(
        r#"{{"id":"{ID}","organization_id":"{ORG}","type":"credit_note","total_taxed":{credit}}}"#
    );
    let path = format!("/billing/v2beta1/invoices/{ID}");
    let result = cx.exchange(GetInvoice::request(ID)?, Method::Get, &path, None, &item);
    let total = result.data()?.get(Invoice::TOTAL_TAXED)?.required()?;
    assert_eq!(
        total.get(GoogleTypeMoney::UNITS)?.required()?,
        -9_007_199_254_740_993
    );
    assert_eq!(total.get(GoogleTypeMoney::NANOS)?.required()?, -2);
    let list = ListInvoices::request()?
        .with(ListInvoices::ORGANIZATION_ID, ORG)?
        .with(ListInvoices::INVOICE_TYPE, "credit_note")?
        .with(ListInvoices::PAGE, 2)?
        .with(ListInvoices::PAGE_SIZE, 1)?;
    let result = financial().exchange(list, Method::Get,
        &format!("/billing/v2beta1/invoices?organization_id={ORG}&invoice_type=credit_note&page=2&page_size=1"),
        None, &format!(r#"{{"invoices":[{item}],"total_count":"2"}}"#));
    assert_eq!(result.page().and_then(Page::total), Some(2));
    let _ = cx.exchange(
        ListInvoiceLines::request(ID)?.with(ListInvoiceLines::PAGE_SIZE, 1000)?,
        Method::Get, &format!("{path}/lines?page_size=1000"), None,
        &format!(r#"{{"invoice_lines":[{{"id":"{OTHER}","invoice_id":"{ID}","organization_id":"{ORG}","unit_price":{EUR},"untaxed_value":{credit}}}],"total_count":1}}"#));
    let _ = cx.exchange(
        ListDiscountLines::request(ID)?.with(ListDiscountLines::PAGE, 1)?,
        Method::Get, &format!("{path}/discount-lines?page=1"), None,
        &format!(r#"{{"discount_lines":[{{"id":"line-1","invoice_line_id":"{OTHER}","value":{EUR}}}],"total_count":1}}"#));
    Ok(())
}

#[test]
fn files_are_json_envelopes_not_countable_pages_or_redirects() -> Result<()> {
    let cx = target(financial(), ID);
    let response = cx.exchange(
        DownloadInvoice::request(ID)?.with(DownloadInvoice::FILE_TYPE, "pdf")?,
        Method::Get,
        &format!("/billing/v2beta1/invoices/{ID}/download?file_type=pdf"),
        None,
        r#"{"name":"invoice.pdf","content_type":"application/pdf","content":"JVBERi0xLjcK"}"#,
    );
    assert!(
        response
            .data()?
            .get(File::CONTENT)?
            .required()?
            .inspect(|s| s == "JVBERi0xLjcK")?
    );
    let export = ExportInvoices::request()?
        .with(ExportInvoices::ORGANIZATION_ID, ORG)?
        .with(ExportInvoices::PAGE_SIZE, 25)?
        .with(ExportInvoices::FILE_TYPE, "csv")?;
    let result = financial().exchange(
        export,
        Method::Get,
        &format!(
            "/billing/v2beta1/export-invoices?organization_id={ORG}&page_size=25&file_type=csv"
        ),
        None,
        r#"{"name":"invoices.csv","content_type":"text/csv; charset=utf-8","content":"aWQK"}"#,
    );
    assert!(result.page().is_none());
    Ok(())
}

#[test]
fn discounts_and_one_shot_coupon_use_query_not_json() -> Result<()> {
    let cx = financial();
    let item = format!(r#"{{"id":"discount-1","organization_id":"{ORG}","value":2.5}}"#);
    let _ = cx.exchange(
        ListDiscounts::request()?.with(ListDiscounts::ORGANIZATION_ID, ORG)?,
        Method::Get,
        &format!("/billing/v2beta1/discounts?organization_id={ORG}"),
        None,
        &format!(r#"{{"discounts":[{item}],"total_count":1}}"#),
    );
    let coupon = RedeemCoupon::request(ORG, "fixture+A&1")?;
    assert_eq!(RedeemCoupon::RISK, Risk::Destructive);
    assert_eq!(format!("{coupon:?}"), "Record([redacted])");
    cx.rejects(&coupon, ContractError::Intent);
    let wrong = Case {
        intent: cx
            .intent
            .redeem_coupon(owner(), "other")
            .accept_commercial_terms(),
        ..cx
    };
    wrong.rejects(&coupon, ContractError::Intent);
    for unconfirmed in [
        wrong.intent.redeem_coupon(owner(), "fixture+A&1"),
        cx.intent
            .accept_contract()
            .redeem_coupon(owner(), "fixture+A&1"),
        cx.intent
            .redeem_coupon(owner(), "fixture+A&1")
            .accept_contract(),
        cx.intent
            .partner_access(owner(), None)
            .accept_commercial_terms()
            .redeem_coupon(owner(), "fixture+A&1"),
    ] {
        Case {
            intent: unconfirmed,
            ..cx
        }
        .rejects(&coupon, ContractError::Intent);
    }
    let approved = Case {
        intent: cx
            .intent
            .redeem_coupon(owner(), "fixture+A&1")
            .accept_commercial_terms(),
        ..cx
    };
    let _ = approved.exchange(
        coupon,
        Method::Post,
        &format!("/billing/v2beta1/redeem-coupon?organization_id={ORG}&code=fixture%2BA%261"),
        None,
        &item,
    );
    Ok(())
}

#[test]
fn monthly_consumption_and_taxes_use_separate_shapes() -> Result<()> {
    let cx = Case {
        account: project(),
        ..financial()
    };
    let request = ListConsumptions::request()?
        .with(ListConsumptions::BILLING_PERIOD, "2026-12")?
        .with(ListConsumptions::PROJECT_ID, PROJECT)?;
    let _ = cx.exchange(request, Method::Get,
        &format!("/billing/v2beta1/consumptions?billing_period=2026-12&project_id={PROJECT}"), None,
        &format!(r#"{{"consumptions":[{{"consumer_id":"{ORG}","project_id":"{PROJECT}","value":{EUR}}}],"total_count":1}}"#));
    let _ = financial().exchange(
        ListTaxes::request(ORG)?.with(ListTaxes::BILLING_PERIOD, "2026-11")?,
        Method::Get,
        &format!("/billing/v2beta1/taxes?organization_id={ORG}&billing_period=2026-11"),
        None,
        r#"{"taxes":[{"currency":"EUR","rate":0.2,"total_tax_value":1.1}],"total_count":1}"#,
    );
    financial().rejects_body(&ListTaxes::request(ORG)?, &format!("/billing/v2beta1/taxes?organization_id={ORG}"),
        r#"{"taxes":[{"currency":"EUR","rate":{"value":0.2},"total_tax_value":{"value":1.1}}],"total_count":1}"#);
    Ok(())
}

#[test]
fn finops_uses_opaque_token_and_repeated_filters() -> Result<()> {
    let cx = Case {
        account: project(),
        ..financial()
    };
    let request = ListCharges::request(ORG)?
        .with(ListCharges::PAGE_TOKEN, "a+/=")?
        .with(ListCharges::PAGE_SIZE, 2)?
        .with(ListCharges::INVOICE_IDS, &[ID, OTHER])?
        .with(ListCharges::PROJECT_IDS, &[PROJECT])?
        .with(ListCharges::RESOURCE_IDS, &["resource-a"])?
        .with(ListCharges::SKUS, &["A", "B"])?
        .with(ListCharges::CLAMP_TO_TIME_RANGE, true)?;
    let path = format!(
        "/billing/v2beta1/charges?page_token=a%2B%2F%3D&page_size=2&invoice_ids={ID}&invoice_ids={OTHER}&organization_id={ORG}&project_ids={PROJECT}&resource_ids=resource-a&skus=A&skus=B&clamp_to_time_range=true"
    );
    let row = format!(
        r#"{{"organization_id":"{ORG}","invoice_id":"{OTHER}","project_id":"{PROJECT}","resource_id":"resource-a","sku":"B","price":{EUR}}}"#
    );
    let response = cx.exchange(
        request,
        Method::Get,
        &path,
        None,
        &format!(r#"{{"charges":[{row}],"next_page_token":"next"}}"#),
    );
    assert_eq!(response.page().map(Page::count), Some(1));
    assert_eq!(response.page().and_then(Page::total), None);
    financial().rejects_body(
        &ListCharges::request(ORG)?,
        &format!("/billing/v2beta1/charges?organization_id={ORG}"),
        r#"{"charges":[],"total_count":0,"next_page_token":null}"#,
    );
    let _ = financial().exchange(
        ListCharges::request(ORG)?,
        Method::Get,
        &format!("/billing/v2beta1/charges?organization_id={ORG}"),
        None,
        r#"{"charges":[],"next_page_token":null}"#,
    );
    Ok(())
}

#[test]
fn no_implicit_account_widening_or_reversed_periods() -> Result<()> {
    let cx = financial();
    let proj = Case {
        account: project(),
        ..cx
    };
    Case::default().rejects(&GetInvoice::request(ID)?, ContractError::Intent);
    cx.rejects(&GetInvoice::request(ID)?, ContractError::Intent);
    target(cx, OTHER).rejects(&GetInvoice::request(ID)?, ContractError::Scope);
    cx.rejects(&ListInvoices::request()?, ContractError::Scope);
    cx.rejects(&ListDiscounts::request()?, ContractError::Scope);
    cx.rejects(&ExportInvoices::request()?, ContractError::Scope);
    cx.rejects(&ListTaxes::request(OTHER)?, ContractError::Scope);
    proj.rejects(&ListTaxes::request(ORG)?, ContractError::Scope);
    proj.rejects(&ListCharges::request(ORG)?, ContractError::Scope);
    proj.rejects(
        &ListCharges::request(ORG)?.with(ListCharges::PROJECT_IDS, &[OTHER])?,
        ContractError::Scope,
    );
    proj.rejects(
        &ListConsumptions::request()?.with(ListConsumptions::ORGANIZATION_ID, ORG)?,
        ContractError::Scope,
    );
    cx.rejects(&ListConsumptions::request()?, ContractError::Missing);
    proj.rejects(
        &ListConsumptions::request()?
            .with(ListConsumptions::ORGANIZATION_ID, ORG)?
            .with(ListConsumptions::PROJECT_ID, PROJECT)?,
        ContractError::Combination,
    );
    for value in [
        "2026-13", "2026-1", "2026-00", "-001-02", "0000-03", "2026-+1",
    ] {
        cx.rejects(
            &ListTaxes::request(ORG)?.with(ListTaxes::BILLING_PERIOD, value)?,
            ContractError::Value,
        );
    }
    cx.rejects(
        &ListCharges::request(ORG)?
            .with(ListCharges::START_DATE_AFTER, "2026-10-01T00:00:00Z")?
            .with(ListCharges::END_DATE_BEFORE, "2026-10-01T00:15:00+01:00")?,
        ContractError::Combination,
    );
    cx.rejects(
        &ListCharges::request(ORG)?.with(ListCharges::INVOICE_IDS, &["not-an-id"])?,
        ContractError::Value,
    );
    cx.rejects(
        &ListCharges::request(ORG)?.with(ListCharges::SKUS, &["a"; 101])?,
        ContractError::Limit,
    );
    target(cx, ID).rejects(
        &ListInvoiceLines::request(ID)?.with(ListInvoiceLines::PAGE_SIZE, 1001)?,
        ContractError::Limit,
    );
    Ok(())
}

#[test]
fn reject_invalid_numbers_files_and_wrong_invoice_identity() -> Result<()> {
    let cx = target(financial(), ID);
    let path = format!("/billing/v2beta1/invoices/{ID}");
    let invoice = GetInvoice::request(ID)?;
    for item in [
        format!(r#"{{"id":"{OTHER}","organization_id":"{ORG}","total_taxed":{EUR}}}"#),
        format!(r#"{{"id":"{ID}","organization_id":"{OTHER}","total_taxed":{EUR}}}"#),
        format!(r#"{{"id":"{ID}","organization_id":"{ORG}"}}"#),
    ] {
        cx.rejects_body(&invoice, &path, &item);
    }
    for money in [
        r#"{"currency_code":"EUR","units":-1,"nanos":1}"#,
        r#"{"currency_code":"EUR","units":1,"nanos":1000000000}"#,
        r#"{"currency_code":"EUR","units":"9223372036854775808","nanos":0}"#,
        r#"{"currency_code":"EUR","units":1}"#,
        r#"{"currency_code":"eur","units":1,"nanos":0}"#,
        r#"{"currency_code":"CAD","units":1,"nanos":0}"#,
    ] {
        cx.rejects_body(
            &invoice,
            &path,
            &format!(r#"{{"id":"{ID}","organization_id":"{ORG}","total_taxed":{money}}}"#),
        );
    }
    for body in [
        r#"{"name":"../escape","content_type":"application/pdf","content":"YQ=="}"#,
        r#"{"name":"a.pdf","content_type":"application/pdf","content":""}"#,
        r#"{"name":"a.pdf","content_type":"application/pdf","content":"bad="}"#,
        r#"{"name":"a.pdf","content_type":"text/csv","content":"YQ=="}"#,
        r#"{"name":"a.pdf","content_type":"application/pdf"}"#,
    ] {
        cx.rejects_body(
            &DownloadInvoice::request(ID)?,
            &format!("{path}/download"),
            body,
        );
    }
    Ok(())
}

#[test]
fn charges_can_overlap_but_clamped_results_must_fit_the_interval() -> Result<()> {
    let cx = financial();
    let list = ListCharges::request(ORG)?
        .with(ListCharges::START_DATE_AFTER, "2026-03-01T00:00:00Z")?
        .with(ListCharges::END_DATE_BEFORE, "2026-03-02T00:00:00Z")?;
    let path = format!(
        "/billing/v2beta1/charges?start_date_after=2026-03-01T00%3A00%3A00Z&end_date_before=2026-03-02T00%3A00%3A00Z&organization_id={ORG}"
    );
    let row = format!(
        r#"{{"charges":[{{"organization_id":"{ORG}","sku":"A","start_date":"2026-02-27T00:00:00Z","end_date":"2026-03-01T01:00:00Z","price":{EUR}}}]}}"#
    );
    cx.rejects_body(&list, &path, &row.replace("03-01", "02-28"));
    let _ = cx.exchange(list, Method::Get, &path, None, &row);
    let clamped = ListCharges::request(ORG)?
        .with(ListCharges::START_DATE_AFTER, "2026-03-01T00:00:00Z")?
        .with(ListCharges::END_DATE_BEFORE, "2026-03-02T00:00:00Z")?
        .with(ListCharges::CLAMP_TO_TIME_RANGE, true)?;
    cx.rejects_body(&clamped, &format!("{path}&clamp_to_time_range=true"), &row);
    Ok(())
}

#[test]
fn finops_rejects_stalled_page_and_wrong_sku_or_account() -> Result<()> {
    let request = ListCharges::request(ORG)?
        .with(ListCharges::PAGE_TOKEN, "same")?
        .with(ListCharges::SKUS, &["A"])?;
    let path = format!("/billing/v2beta1/charges?page_token=same&organization_id={ORG}&skus=A");
    for (org, sku, cursor) in [(ORG, "B", "next"), (OTHER, "A", "next"), (ORG, "A", "same")] {
        financial().rejects_body(&request, &path, &format!(
            r#"{{"charges":[{{"organization_id":"{org}","sku":"{sku}","price":{EUR}}}],"next_page_token":"{cursor}"}}"#));
    }
    Ok(())
}
