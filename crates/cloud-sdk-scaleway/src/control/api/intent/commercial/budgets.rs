use super::*;
use crate::endpoint::ReturnedUrl;

const CHANNELS: [(&str, &str); 3] = [
    ("sms_phone_numbers", "sms"),
    ("email_addresses", "email"),
    ("webhook_urls", "webhook"),
];

fn recipient(kind: &str, value: &str) -> Result<()> {
    valid_text(value)?;
    match kind {
        "sms" => {
            let digits = value.strip_prefix('+').ok_or(ContractError::Value)?;
            if !(1..=15).contains(&digits.len())
                || digits.starts_with('0')
                || !digits.bytes().all(|b| b.is_ascii_digit())
            {
                return Err(ContractError::Value);
            }
            Ok(())
        }
        "email" => email(value),
        "webhook" => ReturnedUrl::new(value)
            .map(|_| ())
            .map_err(|_| ContractError::Value),
        _ => Err(ContractError::Value),
    }
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let evidence = intent.commercial();
    if spec.key.starts_with("billing/v2/ElectronicBillingApi/") {
        if evidence.eligibility != Eligibility::Electronic(organization(s)?)
            || spec.method != Method::Get && !evidence.terms
        {
            return Err(ContractError::Intent);
        }
        dates(
            input_time(s, "starts_after")?,
            input_time(s, "stops_before")?,
        )?;
        return dates(input_time(s, "starts_at")?, input_time(s, "stops_at")?);
    }
    if evidence.currency.is_none() {
        return Err(ContractError::Intent);
    }
    if s.get("budget_id").is_some() && spec.method != Method::Get {
        let count = evidence
            .target
            .and_then(|target| target.reviewed_alerts)
            .ok_or(ContractError::Intent)?;
        if count > 10 || spec.method == Method::Post && count == 10 {
            return Err(ContractError::Limit);
        }
    }
    for field in ["consumption_limit", "threshold"] {
        if let Some(value) = s.get(field)
            && value.integer()? <= 0
        {
            return Err(ContractError::Value);
        }
    }
    for (field, kind) in CHANNELS {
        if let Some(Part::Array(values)) = s.get(field) {
            for (index, value) in values.iter().enumerate() {
                let text = value.text()?;
                recipient(kind, text)?;
                if values.iter().take(index).any(|p| p.text() == Ok(text)) {
                    return Err(ContractError::Duplicate);
                }
            }
        }
    }
    Ok(())
}

fn id(s: Subject<'_>, item: &Value, key: &str) -> Result<()> {
    check_account(s.account(), item)?;
    for parent in ["budget_id", "budget_alert_id"] {
        if let (Some(expected), Some(actual)) = (s.get(parent), item.get(parent)?) {
            echo(actual, expected)?;
        }
    }
    let value = item.required("id")?;
    value.with_text(segment)??;
    if let Some(expected) = s.path(key) {
        echo(value, expected)?;
    }
    Ok(())
}

fn check_parent(parent: &Value, key: &str, child: &Value) -> Result<()> {
    if let Some(actual) = child.get(key)? {
        parent
            .required("id")?
            .with_text(|expected| equal(actual, expected))??;
    }
    Ok(())
}

fn notification(s: Subject<'_>, item: &Value) -> Result<()> {
    id(s, item, "budget_alert_notification_id")?;
    let recipients = item.required("recipients")?.array()?;
    if recipients.is_empty() || recipients.len() > 100 {
        return Err(ContractError::Limit);
    }
    item.required("type")?.with_text(|kind| {
        for value in recipients {
            value.with_text(|v| recipient(kind, v))??;
        }
        // Confirm the same set, even if the service reorders the recipients.
        for (field, channel) in CHANNELS {
            if let Some(Part::Array(sent)) = s.get(field)
                && (channel != kind
                    || recipients.len() != sent.len()
                    || !sent
                        .iter()
                        .all(|p| recipients.iter().any(|r| echo(r, p).is_ok())))
            {
                return Err(ContractError::Scope);
            }
        }
        Ok(())
    })?
}

fn alert(s: Subject<'_>, item: &Value) -> Result<()> {
    id(s, item, "budget_alert_id")?;
    if item.required("threshold")?.unsigned()? == 0 {
        return Err(ContractError::Value);
    }
    selected(s, "threshold", item, "threshold")?;
    if let Some(notifications) = item.get("notifications")? {
        for child in notifications.array()? {
            check_parent(item, "budget_alert_id", child)?;
            notification(s, child)?;
        }
    }
    Ok(())
}

fn budget(s: Subject<'_>, item: &Value) -> Result<()> {
    check_org(s, item)?;
    id(s, item, "budget_id")?;
    item.required("enabled")?.boolean()?;
    selected(s, "enabled", item, "enabled")?;
    let limit = item.required("consumption_limit")?;
    billing::money(s, limit)?;
    let units = validation::signed(limit.required("units")?)?;
    if !(1..=i64::from(u32::MAX)).contains(&units) || limit.required("nanos")?.signed()? != 0 {
        return Err(ContractError::Value);
    }
    if let Some(sent) = s.get("consumption_limit")
        && sent.integer()? != i128::from(units)
    {
        return Err(ContractError::Scope);
    }
    if let Some(alerts) = item.get("alerts")? {
        let list = alerts.array()?;
        if list.len() > 10 {
            return Err(ContractError::Limit);
        }
        for child in list {
            check_parent(item, "budget_id", child)?;
            alert(s, child)?;
        }
    }
    Ok(())
}

fn address(s: Subject<'_>, item: &Value) -> Result<()> {
    check_org(s, item)?;
    id(s, item, "electronic_address_id")?;
    required_text(item, "value")?;
    selected(s, "value", item, "value")?;
    let start = time(item, "starts_at")?;
    let stop = time(item, "stops_at")?;
    dates(start, stop)?;
    for (field, actual) in [("starts_at", start), ("stops_at", stop)] {
        if let Some(sent) = input_time(s, field)?
            && actual != Some(sent)
        {
            return Err(ContractError::Scope);
        }
    }
    if let Some(min) = input_time(s, "starts_after")?
        && start.is_none_or(|t| t < min)
    {
        return Err(ContractError::Scope);
    }
    if let Some(max) = input_time(s, "stops_before")?
        && stop.is_none_or(|t| t >= max)
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, action: &str, data: &Value) -> Result<()> {
    match action {
        "ListBudgets" => {
            for item in data.required("budgets")?.array()? {
                budget(s, item)?;
            }
        }
        "ListElectronicAddresses" => {
            for item in data.required("electronic_addresses")?.array()? {
                address(s, item)?;
            }
        }
        "GetBudget" | "CreateBudget" | "UpdateBudget" => budget(s, data)?,
        "CreateBudgetAlert" | "UpdateBudgetAlert" => alert(s, data)?,
        "CreateBudgetAlertNotification" | "UpdateBudgetAlertNotification" => notification(s, data)?,
        "GetElectronicAddress" | "CreateElectronicAddress" | "UpdateElectronicAddress" => {
            address(s, data)?
        }
        _ => return Err(ContractError::Route),
    }
    Ok(())
}
