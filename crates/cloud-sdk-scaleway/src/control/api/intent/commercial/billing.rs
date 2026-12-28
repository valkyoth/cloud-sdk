use super::*;
use crate::identity::ResourceId;

pub(super) fn request(s: Subject<'_>, spec: &Spec, action: &str, intent: Intent<'_>) -> Result<()> {
    let evidence = intent.commercial();
    let org = s.account().organization();
    if let Some((id, _)) = evidence.currency
        && Some(id) != org
    {
        return Err(ContractError::Scope);
    }
    if action == "ListConsumptions" {
        require_selector(s, &["organization_id", "project_id"])?;
        if s.account().project().is_some() && s.query("project_id").is_none() {
            return Err(ContractError::Scope);
        }
    } else if action == "ListCharges" {
        if org.is_none() || s.account().project().is_some() && s.query("project_ids").is_none() {
            return Err(ContractError::Scope);
        }
        if let Some(Part::Array(ids)) = s.query("invoice_ids") {
            for id in ids {
                ResourceId::new(id.text()?).map_err(|_| ContractError::Value)?;
            }
        }
        dates(
            input_time(s, "start_date_after")?,
            input_time(s, "end_date_before")?,
        )?;
    } else {
        organization(s)?;
    }
    // Never let an omitted selector widen a request to all managed accounts.
    if matches!(
        action,
        "ListInvoices" | "ExportInvoices" | "ListDiscounts" | "ListBudgets"
    ) && s.query("organization_id").is_none()
    {
        return Err(ContractError::Scope);
    }
    for key in [
        "invoice_id",
        "budget_id",
        "budget_alert_id",
        "budget_alert_notification_id",
        "electronic_address_id",
    ] {
        if let Some(id) = s.get(key) {
            let target = evidence.target.ok_or(ContractError::Intent)?;
            if Some(target.org) != org || id.text()? != target.id.as_str() {
                return Err(ContractError::Scope);
            }
            if target.reviewed_alerts.is_some() && key != "budget_id" {
                return Err(ContractError::Intent);
            }
        }
    }
    if spec.version == ApiVersion::V2 {
        return budgets::request(s, spec, intent);
    }
    if action == "RedeemCoupon" {
        let code = s.query("code").ok_or(ContractError::Missing)?.text()?;
        if !evidence.terms || evidence.eligibility != Eligibility::Coupon(organization(s)?, code) {
            return Err(ContractError::Intent);
        }
    }
    if let Some(period) = s.query("billing_period") {
        let value = period.text()?;
        let Some((year, month)) = value.split_once('-') else {
            return Err(ContractError::Value);
        };
        if year.len() != 4
            || year == "0000"
            || month.len() != 2
            || !year
                .bytes()
                .chain(month.bytes())
                .all(|b| b.is_ascii_digit())
            || !("01"..="12").contains(&month)
        {
            return Err(ContractError::Value);
        }
    }
    dates(
        input_time(s, "billing_period_start_after")?,
        input_time(s, "billing_period_start_before")?,
    )
}

// Generated money validation has already checked signed units, nanos and currency syntax.
pub(super) fn money(s: Subject<'_>, value: &Value) -> Result<CurrencyCode> {
    let code = value
        .required("currency_code")?
        .with_text(CurrencyCode::new)?
        .map_err(|_| ContractError::Value)?;
    if s.intent
        .reviewed_currency()
        .is_some_and(|expected| expected != code)
    {
        return Err(ContractError::Scope);
    }
    Ok(code)
}

fn invoice(s: Subject<'_>, item: &Value) -> Result<()> {
    check_org(s, item)?;
    item.required("id")?;
    selected(s, "invoice_id", item, "id")?;
    selected(s, "invoice_type", item, "type")?;
    dates(time(item, "start_date")?, time(item, "stop_date")?)?;
    let code = money(s, item.required("total_taxed")?)?;
    for field in [
        "total_untaxed",
        "total_tax",
        "total_discount",
        "total_undiscount",
    ] {
        if let Some(amount) = item.get(field)?
            && money(s, amount)? != code
        {
            return Err(ContractError::Combination);
        }
    }
    Ok(())
}

fn file(data: &Value, pdf: bool) -> Result<()> {
    // Treat names as untrusted display metadata. No file paths or URLs.
    let name = data.required("name")?;
    name.with_text(|name| {
        if name.len() > 255 {
            return Err(ContractError::Limit);
        }
        if matches!(name, "." | "..") || name.contains(['/', '\\', ':']) {
            return Err(ContractError::Value);
        }
        valid_text(name)
    })??;
    required_text(data, "content_type")?.with_text(|mime| {
        let expected = if pdf { "application/pdf" } else { "text/csv" };
        if !mime
            .split(';')
            .next()
            .is_some_and(|v| v.trim().eq_ignore_ascii_case(expected))
        {
            return Err(ContractError::Value);
        }
        Ok(())
    })??;
    data.required("content")?.with_text(|value| {
        // The protected JSON reader bounds text and the projected rule verifies Base64.
        if value.is_empty() {
            return Err(ContractError::Value);
        }
        Ok(())
    })?
}

fn charge(s: Subject<'_>, item: &Value) -> Result<()> {
    check_org(s, item)?;
    required_text(item, "sku")?;
    money(s, item.required("price")?)?;
    for (filter, name) in [
        ("invoice_ids", "invoice_id"),
        ("project_ids", "project_id"),
        ("resource_ids", "resource_id"),
        ("resource_names", "resource_name"),
        ("skus", "sku"),
    ] {
        selected(s, filter, item, name)?;
    }
    let start = time(item, "start_date")?;
    let end = time(item, "end_date")?;
    // The documented end instant is inclusive.
    if let (Some(a), Some(b)) = (start, end)
        && a > b
    {
        return Err(ContractError::Combination);
    }
    // Unclamped charges may straddle a boundary but cannot be wholly
    // outside the selected interval. Clamped charges must fit inside it.
    let clamp = matches!(s.query("clamp_to_time_range"), Some(Part::Bool(true)));
    if let Some(min) = input_time(s, "start_date_after")?
        && (if clamp { start } else { end }).is_none_or(|t| t < min)
    {
        return Err(ContractError::Scope);
    }
    if let Some(max) = input_time(s, "end_date_before")?
        && (if clamp { end } else { start }).is_none_or(|t| t > max)
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, action: &str, data: &Value) -> Result<()> {
    if let (Some(expected), Some(actual)) = (s.path("invoice_id"), data.get("invoice_id")?) {
        echo(actual, expected)?;
    }
    let list = match action {
        "GetInvoice" => return invoice(s, data),
        "DownloadInvoice" => return file(data, true),
        "ExportInvoices" => return file(data, false),
        "RedeemCoupon" => return discount(s, data),
        "ListInvoices" => "invoices",
        "ListInvoiceLines" => "invoice_lines",
        "ListDiscounts" => "discounts",
        "ListDiscountLines" => "discount_lines",
        "ListCharges" => {
            if let Some(token) = data.get("next_page_token")?
                && token.kind() != Kind::Null
                && token.with_text(|v| v.len() > 4096)?
            {
                return Err(ContractError::Limit);
            }
            "charges"
        }
        "ListTaxes" => "taxes",
        "ListConsumptions" => "consumptions",
        _ => return Err(ContractError::Route),
    };
    for item in data.required(list)?.array()? {
        check_account(s.account(), item)?;
        match list {
            "invoices" => invoice(s, item)?,
            "invoice_lines" => {
                check_org(s, item)?;
                item.required("id")?;
                selected(s, "invoice_id", item, "invoice_id")?;
                let code = money(s, item.required("untaxed_value")?)?;
                if let Some(unit) = item.get("unit_price")?
                    && money(s, unit)? != code
                {
                    return Err(ContractError::Combination);
                }
            }
            "discounts" => discount(s, item)?,
            "discount_lines" => {
                required_text(item, "id")?;
                item.required("invoice_line_id")?;
                if item.get("invoice_id")?.is_some() {
                    selected(s, "invoice_id", item, "invoice_id")?;
                }
                money(s, item.required("value")?)?;
            }
            "charges" => charge(s, item)?,
            "taxes" => {
                let code = item
                    .required("currency")?
                    .with_text(CurrencyCode::new)?
                    .map_err(|_| ContractError::Value)?;
                if s.intent
                    .reviewed_currency()
                    .is_some_and(|expected| expected != code)
                {
                    return Err(ContractError::Scope);
                }
                // SDK evidence lowers the protobuf wrappers to nullable JSON numbers.
                if !["rate", "total_tax_value"].iter().any(|key| {
                    item.get(key)
                        .is_ok_and(|v| v.is_some_and(|n| n.kind() == Kind::Number))
                }) {
                    return Err(ContractError::Missing);
                }
            }
            "consumptions" => {
                let consumer = required_text(item, "consumer_id")?;
                if let Some(org) = s.account().organization() {
                    equal(consumer, org.as_str())?;
                } else {
                    consumer
                        .with_text(|v| OrganizationId::new(v).map(|_| ()))?
                        .map_err(|_| ContractError::Value)?;
                }
                selected(s, "project_id", item, "project_id")?;
                selected(s, "category_name", item, "category_name")?;
                money(s, item.required("value")?)?;
            }
            _ => return Err(ContractError::Route),
        }
    }
    Ok(())
}

fn discount(s: Subject<'_>, item: &Value) -> Result<()> {
    check_org(s, item)?;
    required_text(item, "id")?;
    dates(time(item, "start_date")?, time(item, "stop_date")?)
}
