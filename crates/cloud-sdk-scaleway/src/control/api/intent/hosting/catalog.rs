use super::*;
use offers::{
    ControlPanel as Panel, GoogleTypeMoney as Money, Offer as O, OfferCommitment as Term,
    OfferOption as OptionRow,
};

const MAX_TERMS: usize = 8;

fn amount(units: i64, nanos: i64) -> Result<u128> {
    let units = u128::try_from(units).map_err(|_| ContractError::Value)?;
    let nanos = u128::try_from(nanos).map_err(|_| ContractError::Value)?;
    units
        .checked_mul(1_000_000_000)
        .and_then(|v| v.checked_add(nanos))
        .ok_or(ContractError::Limit)
}

fn price(money: &View<'_, Money>, currency: &str) -> Result<u128> {
    expect(money.get(Money::CURRENCY_CODE)?, currency)?;
    amount(
        money.get(Money::UNITS)?.required()?,
        i64::from(money.get(Money::NANOS)?.required()?),
    )
}

pub(super) fn check_price(data: &Value) -> Result<()> {
    if let Some(price) = data.get("price")? {
        amount(
            validation::signed(price.required("units")?)?,
            price.required("nanos")?.signed()?,
        )?;
    }
    Ok(())
}

pub(super) fn check_term(mut term: &Value) -> Result<()> {
    for _ in 0..MAX_TERMS {
        term.required("id")?.with_text(identifier)??;
        if term.required("duration_in_month")?.signed()? <= 0 {
            return Err(ContractError::Value);
        }
        check_price(term)?;
        let Some(next) = term.get("next")? else {
            return Ok(());
        };
        term = next;
    }
    Err(ContractError::Limit)
}

pub(super) fn offer(s: Subject<'_>, data: &Value) -> Result<()> {
    context(s, data)?;
    equal(data.required("region")?, region(s)?.as_str())?;
    data.required("id")?.with_text(uuid)??;
    data.required("name")?.with_text(tag)??;
    check_price(data)?;
    if let Some(options) = data.get("options")? {
        let options = options.array()?;
        unique(options, "id", 64)?;
        for option in options {
            option.required("id")?.with_text(identifier)??;
            option.required("name")?.with_text(identifier)??;
            let min = option.required("min_value")?.signed()?;
            let max = option.required("max_value")?.signed()?;
            if min < 0
                || max < min
                || option
                    .get("current_value")?
                    .map(Value::signed)
                    .transpose()?
                    .is_some_and(|v| v < 0)
            {
                return Err(ContractError::Value);
            }
            check_price(option)?;
        }
    }
    if let Some(terms) = data.get("commitments")? {
        let terms = terms.array()?;
        unique(terms, "id", 32)?;
        let mut default = false;
        for term in terms {
            check_term(term)?;
            if term
                .get("is_default")?
                .is_some_and(|v| v.boolean() == Ok(true))
            {
                if default {
                    return Err(ContractError::Duplicate);
                }
                default = true;
            }
        }
    }
    let filters = array(s, "control_panels", 16)?;
    let matches = |v: &Value| filters.is_none_or(|f| f.iter().any(|key| echo(v, key).is_ok()));
    let mut matched = false;
    if let Some(panel) = data.get("control_panel_name")? {
        panel.with_text(identifier)??;
        matched = matches(panel);
    }
    if let Some(items) = data.get("control_panels")? {
        let items = items.array()?;
        panels(items)?;
        for item in items {
            matched |= matches(item.required("name")?);
        }
    }
    if filters.is_some() && !matched {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn panels(items: &[Value]) -> Result<()> {
    unique(items, "name", 16)?;
    for item in items {
        item.required("name")?.with_text(identifier)??;
        item.required("available")?.boolean()?;
        if let Some(url) = item.get("logo_url")? {
            url.with_text(|v| {
                if v.is_empty() {
                    Ok(())
                } else {
                    panel::https(v)
                }
            })??;
        }
        if let Some(languages) = item.get("available_languages")? {
            let languages = languages.array()?;
            if languages.len() > 32 {
                return Err(ContractError::Limit);
            }
            for (i, lang) in languages.iter().enumerate() {
                lang.with_text(identifier)??;
                if languages
                    .iter()
                    .take(i)
                    .any(|l| lang.with_text(|a| equal(l, a).is_ok()) == Ok(true))
                {
                    return Err(ContractError::Duplicate);
                }
            }
        }
    }
    Ok(())
}

fn review_term(mut term: View<'_, Term>, selection: &HostingOffer<'_>) -> Result<()> {
    let mut expected = selection.terms.iter();
    loop {
        let next = expected.next().ok_or(ContractError::Intent)?;
        expect(term.get(Term::ID)?, next.id)?;
        let kind = if expected.len().checked_add(1) == Some(selection.terms.len()) {
            "first_commitment"
        } else {
            "next_commitment"
        };
        expect(term.get(Term::TYPE_)?, kind)?;
        confirm(matches!(next.billing_mode, "sample" | "purchase_order"))?;
        expect(term.get(Term::BILLING_MODE)?, next.billing_mode)?;
        confirm(
            u32::try_from(term.get(Term::DURATION_IN_MONTH)?.required()?).ok() == Some(next.months),
        )?;
        if price(&term.get(Term::PRICE)?.required()?, selection.currency)? > next.max_nanos {
            return Err(ContractError::Limit);
        }
        let Presence::Value(child) = term.get(Term::NEXT)? else {
            return confirm(expected.len() == 0);
        };
        term = child;
    }
}

// The hosting receipt has its own generated model. Compare the full chain,
// not just the first commitment ID, against the independently selected terms.
pub(super) fn receipt(term: &Value, spec: &HostingOffer<'_>) -> Result<()> {
    let mut next = Some(term);
    for (index, expected) in spec.terms.iter().enumerate() {
        let current = next.ok_or(ContractError::Missing)?;
        equal(current.required("id")?, expected.id)?;
        equal(
            current.required("type")?,
            if index == 0 {
                "first_commitment"
            } else {
                "next_commitment"
            },
        )?;
        equal(current.required("billing_mode")?, expected.billing_mode)?;
        if current.required("duration_in_month")?.signed()? != i64::from(expected.months) {
            return Err(ContractError::Scope);
        }
        let price = current.required("price")?;
        equal(price.required("currency_code")?, spec.currency)?;
        if amount(
            validation::signed(price.required("units")?)?,
            price.required("nanos")?.signed()?,
        )? > expected.max_nanos
        {
            return Err(ContractError::Limit);
        }
        next = current.get("next")?;
    }
    if next.is_some() {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn commitments(s: Subject<'_>, selection: &HostingOffer<'_>) -> Result<()> {
    let quoted = selection.catalog.get(O::COMMITMENTS)?;
    if selection.terms.len() > MAX_TERMS {
        return Err(ContractError::Limit);
    }
    if let Some(first) = selection.terms.first() {
        confirm(required(s, "offer_commitment_id")? == first.id)?;
        for term in quoted.required()?.iter() {
            let term = term?;
            if term
                .get(Term::ID)?
                .required()?
                .inspect(|id| id == first.id)?
            {
                return review_term(term, selection);
            }
        }
        return Err(ContractError::Scope);
    }
    confirm(s.get("offer_commitment_id").is_none())?;
    if let Presence::Value(items) = quoted {
        for term in items.iter() {
            confirm(!term?.get(Term::IS_DEFAULT)?.required()?)?;
        }
    }
    Ok(())
}

fn quota(row: &View<'_, OptionRow>, expected: HostingQuantity<'_>, currency: &str) -> Result<u128> {
    let min = row.get(OptionRow::MIN_VALUE)?.required()?;
    let max = row.get(OptionRow::MAX_VALUE)?.required()?;
    let requested = i32::try_from(expected.quantity).map_err(|_| ContractError::Limit)?;
    if !(min..=max).contains(&requested) || expected.quantity < expected.used {
        return Err(ContractError::Limit);
    }
    confirm(row.get(OptionRow::NAME)?.required()?.inspect(|name| {
        matches!(
            name,
            "domain_count"
                | "email_count"
                | "storage_gb"
                | "vcpu_count"
                | "ram_gb"
                | "backup"
                | "dedicated_ip"
                | "email_storage_gb"
                | "database_count"
                | "support"
                | "additional_email"
        )
    })?)?;
    if let Presence::Value(warning) = row.get(OptionRow::QUOTA_WARNING)? {
        confirm(warning.inspect(|w| matches!(w, "unknown_warning" | "usage_low_warning"))?)?;
    }
    price(&row.get(OptionRow::PRICE)?.required()?, currency)?
        .checked_mul(u128::from(expected.quantity))
        .ok_or(ContractError::Limit)
}

fn options(s: Subject<'_>, spec: &HostingOffer<'_>, mut total: u128) -> Result<()> {
    let rows = array(s, "offer_options", 64)?.unwrap_or_default();
    confirm(rows.len() == spec.options.len())?;
    for (index, (row, expected)) in rows.iter().zip(spec.options).enumerate() {
        let row = object(s, row)?;
        confirm(required(row, "id")? == expected.id)?;
        confirm(
            row.get("quantity")
                .ok_or(ContractError::Missing)?
                .integer()?
                == i128::from(expected.quantity),
        )?;
        if spec.options.iter().take(index).any(|o| o.id == expected.id) {
            return Err(ContractError::Duplicate);
        }
        let mut cost = None;
        for option in spec.catalog.get(O::OPTIONS)?.required()?.iter() {
            let option = option?;
            if option
                .get(OptionRow::ID)?
                .required()?
                .inspect(|id| id == expected.id)?
            {
                cost = Some(quota(&option, *expected, spec.currency)?);
                break;
            }
        }
        total = total
            .checked_add(cost.ok_or(ContractError::Scope)?)
            .ok_or(ContractError::Limit)?;
    }
    if total > spec.max_nanos {
        return Err(ContractError::Limit);
    }
    Ok(())
}

pub(super) fn approve(s: Subject<'_>, spec: &HostingOffer<'_>) -> Result<()> {
    let offer = spec.catalog;
    if s.path("hosting_id").map(Part::text).transpose()? != spec.hosting {
        return Err(ContractError::Scope);
    }
    expect(offer.get(O::ID)?, spec.id)?;
    expect(offer.get(O::REGION)?, region(s)?.as_str())?;
    confirm(offer.get(O::AVAILABLE)?.required()? && !offer.get(O::END_OF_LIFE)?.required()?)?;
    if let Presence::Value(warning) = offer.get(O::QUOTA_WARNING)? {
        confirm(warning.inspect(|w| matches!(w, "unknown_warning" | "usage_low_warning"))?)?;
    }
    panel_name(spec.panel)?;
    if let Presence::Value(panel) = offer.get(O::CONTROL_PANEL_NAME)? {
        expect(Presence::Value(panel), spec.panel)?;
    }
    if let Presence::Value(panels) = offer.get(O::CONTROL_PANELS)? {
        let mut available = false;
        for panel in panels.iter() {
            let panel = panel?;
            if panel
                .get(Panel::NAME)?
                .required()?
                .inspect(|v| v == spec.panel)?
            {
                available = panel.get(Panel::AVAILABLE)?.required()?;
                if let Some(lang) = s.get("language") {
                    let languages = panel.get(Panel::AVAILABLE_LANGUAGES)?.required()?;
                    confirm(languages.iter().any(|l| {
                        l.is_ok_and(|v| v.inspect(|v| lang.text() == Ok(v)) == Ok(true))
                    }))?;
                }
            }
        }
        confirm(available)?;
    } else {
        expect(offer.get(O::CONTROL_PANEL_NAME)?, spec.panel)?;
        confirm(s.get("language").is_none())?;
    }
    commitments(s, spec)?;
    options(
        s,
        spec,
        price(&offer.get(O::PRICE)?.required()?, spec.currency)?,
    )
}
