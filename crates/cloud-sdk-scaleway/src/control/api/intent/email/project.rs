use super::*;
use crate::{identity::Zone, wire::scalar::Duration};
use core::net::IpAddr;

fn duration(value: &str) -> Result<Duration> {
    let d = if value.ends_with('s') {
        Duration::parse(value)?
    } else {
        Duration::new(crate::wire::scalar::parse_i64(value)?, 0)?
    };
    if d.seconds() < 0 || d.nanos() < 0 {
        return Err(ContractError::Value);
    }
    Ok(d)
}

fn subscribe(s: Subject<'_>) -> Result<()> {
    let EmailReview::Subscribe {
        project,
        catalog,
        name,
        commitment,
    } = review(s)?
    else {
        return Err(ContractError::Intent);
    };
    if project != project_id(s)? || name != text(s, "name")? || name == "unknown_name" {
        return Err(ContractError::Intent);
    }
    let entries = catalog
        .data()?
        .get(ListOffersResponse::OFFERS)?
        .required()?;
    for entry in entries.iter() {
        let offer = entry?;
        if offer.get(Offer::NAME)?.required()?.inspect(|v| v == name)? {
            let period = match offer.get(Offer::COMMITMENT_PERIOD)? {
                Presence::Value(t) => Some(t.inspect(duration)??),
                Presence::Null => None,
                Presence::Absent => return Err(ContractError::Missing),
            };
            return (period == commitment)
                .then_some(())
                .ok_or(ContractError::Intent);
        }
    }
    Err(ContractError::Intent)
}

fn quotas(item: &Value, public_offer: bool) -> Result<()> {
    for name in [
        "max_domains",
        "max_dedicated_ips",
        "included_monthly_emails",
        "max_webhooks_per_domain",
        "max_custom_blocklists_per_domain",
    ] {
        // The public catalog uses -1 on these maxima only. Preserve the
        // sentinel as signed metadata, never a count or a grant of usage.
        let sentinel = public_offer
            && matches!(
                name,
                "max_domains" | "max_webhooks_per_domain" | "max_custom_blocklists_per_domain"
            );
        let minimum = if sentinel { -1 } else { 0 };
        if let Some(value) = item.get(name)?
            && value.signed()? < minimum
        {
            return Err(ContractError::Value);
        }
    }
    if let Some(sla) = item.get("sla")?
        && !sla.with_number(|v| v.parse::<f64>().is_ok_and(|n| (0.0..=100.0).contains(&n)))?
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn offers(data: &Value) -> Result<()> {
    let entries = data.required("offers")?.array()?;
    unique(entries, Some("name"), 100)?;
    // ListOffers has no paging parameters, unlike ListOfferSubscriptions.
    if validation::unsigned(data.required("total_count")?)?
        != u64::try_from(entries.len()).map_err(|_| ContractError::Limit)?
    {
        return Err(ContractError::Combination);
    }
    for item in entries {
        quotas(item, true)?;
        if let Some(t) = optional(item, "commitment_period")? {
            t.with_text(duration)??;
        }
    }
    Ok(())
}

fn nanos(seconds: i64, fraction: impl Into<i128>) -> Result<i128> {
    i128::from(seconds)
        .checked_mul(1_000_000_000)
        .and_then(|v| v.checked_add(fraction.into()))
        .ok_or(ContractError::Limit)
}

fn commitment_bound(s: Subject<'_>, item: &Value) -> Result<()> {
    let EmailReview::Subscribe { commitment, .. } = review(s)? else {
        return Err(ContractError::Intent);
    };
    // Both dates are nullable. Missing dates do not attest a commitment;
    // a reported interval must not extend past the reviewed term.
    if let (Some(start), Some(end)) = (
        instant(item, "subscribed_at")?,
        instant(item, "cancellation_available_at")?,
    ) {
        let period = match commitment {
            Some(d) => nanos(d.seconds(), d.nanos())?,
            None => 0,
        };
        let latest = nanos(start.seconds(), start.nanos())?
            .checked_add(period)
            .ok_or(ContractError::Limit)?;
        if nanos(end.seconds(), end.nanos())? > latest {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

fn subscriptions(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    let entries = if op == ListOfferSubscriptions::ID {
        data.required("offer_subscriptions")?.array()?
    } else {
        core::slice::from_ref(data)
    };
    if entries.len() > 100 {
        return Err(ContractError::Limit);
    }
    for item in entries {
        ownership(s, item, true)?;
        item.required("offer_name")?.with_text(|v| line(v, 128))??;
        matches_if(s, "name", item, "offer_name")?;
        matches_if(s, "offer_name", item, "offer_name")?;
        chronology(item, "subscribed_at", "cancellation_available_at")?;
        if op == UpdateOfferSubscription::ID {
            commitment_bound(s, item)?;
        }
        quotas(item, false)?;
    }
    Ok(())
}

fn pools(s: Subject<'_>, data: &Value) -> Result<()> {
    let pools = data.required("pools")?.array()?;
    if pools.len() > 1000 {
        return Err(ContractError::Limit);
    }
    for item in pools {
        ownership(s, item, false)?;
        item.required("status")?.with_text(|v| line(v, 64))??;
        if let Some(zone) = optional(item, "zone")?
            && !zone.with_text(|v| Zone::parse(v).is_ok_and(|z| z.region() == Region::FrPar))?
        {
            return Err(ContractError::Scope);
        }
        if let Some(ips) = item.get("ips")? {
            let ips = ips.array()?;
            unique(ips, None, 256)?;
            for ip in ips {
                if !ip.with_text(|v| v.parse::<IpAddr>().is_ok())? {
                    return Err(ContractError::Value);
                }
            }
        }
        if let Some(host) = optional(item, "reverse")? {
            host.with_text(|v| domains::name(v.strip_suffix('.').unwrap_or(v)))??;
        }
        if let Some(details) = optional(item, "details")? {
            details.with_text(|v| messages::details(v, 8192))??;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Unset,
    Other,
}

fn frequency(raw: &str) -> Frequency {
    match raw {
        "daily" => Frequency::Daily,
        "weekly" => Frequency::Weekly,
        "monthly" => Frequency::Monthly,
        "unknown_frequency" => Frequency::Unset,
        _ => Frequency::Other,
    }
}

#[derive(PartialEq, Eq)]
struct Schedule {
    enabled: bool,
    frequency: Frequency,
    hour: u32,
    day: u32,
}

impl Schedule {
    fn read(view: View<'_, ProjectSettings>) -> Result<Self> {
        use ProjectSettingsPeriodicReport as Report;
        let details = view.get(ProjectSettings::PERIODIC_REPORT)?.required()?;
        let schedule = Self {
            enabled: details.get(Report::ENABLED)?.required()?,
            frequency: details
                .get(Report::FREQUENCY)?
                .required()?
                .inspect(frequency)?,
            hour: details.get(Report::SENDING_HOUR)?.required()?,
            day: details.get(Report::SENDING_DAY)?.required()?,
        };
        schedule.validate()?;
        Ok(schedule)
    }

    fn validate(&self) -> Result<()> {
        let day_ok = match self.frequency {
            Frequency::Monthly => (1..=28).contains(&self.day),
            Frequency::Weekly => (1..=7).contains(&self.day),
            Frequency::Daily => self.day == 0,
            Frequency::Unset => !self.enabled && self.day == 0,
            Frequency::Other => self.day <= 28,
        };
        if !day_ok || self.hour >= 24 {
            return Err(ContractError::Value);
        }
        Ok(())
    }

    fn change(s: Subject<'_>) -> Result<Self> {
        let EmailReview::Reports {
            project,
            current,
            enabled,
        } = review(s)?
        else {
            return Err(ContractError::Intent);
        };
        if project != project_id(s)? {
            return Err(ContractError::Scope);
        }
        let fields = object(s.get("periodic_report").ok_or(ContractError::Missing)?)?;
        if fields.is_empty() {
            return Err(ContractError::Missing);
        }
        let mut next = Self::read(current.data()?)?;
        for field in fields {
            match (field.field.name, &field.part) {
                ("enabled", Part::Bool(value)) => next.enabled = *value,
                ("frequency", Part::Text(value)) if *value != "unknown_frequency" => {
                    next.frequency = frequency(value);
                }
                ("sending_hour", Part::Unsigned(value)) => {
                    next.hour = u32::try_from(*value).map_err(|_| ContractError::Value)?;
                }
                ("sending_day", Part::Unsigned(value)) => {
                    next.day = u32::try_from(*value).map_err(|_| ContractError::Value)?;
                }
                _ => return Err(ContractError::Value),
            }
        }
        if next.frequency == Frequency::Daily && member(fields, "sending_day").is_none() {
            next.day = 0;
        }
        if next.frequency == Frequency::Other || next.enabled != enabled {
            return Err(ContractError::Intent);
        }
        next.validate()?;
        Ok(next)
    }
}

pub(super) fn request(s: Subject<'_>, op: &str) -> Result<()> {
    match op {
        UpdateOfferSubscription::ID => subscribe(s),
        UpdateProjectSettings::ID => Schedule::change(s).map(|_| ()),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        GetProjectSettings::ID | UpdateProjectSettings::ID => {
            let schedule = Schedule::read(View::new(data)?)?;
            if op == UpdateProjectSettings::ID && schedule != Schedule::change(s)? {
                return Err(ContractError::Scope);
            }
            Ok(())
        }
        GetProjectConsumption::ID => {
            ownership(s, data, false)?;
            for name in [
                "domains_count",
                "dedicated_ips_count",
                "monthly_emails_count",
                "webhooks_count",
                "custom_blocklists_count",
            ] {
                if data.required(name)?.signed()? < 0 {
                    return Err(ContractError::Value);
                }
            }
            Ok(())
        }
        ListOffers::ID => offers(data),
        ListOfferSubscriptions::ID | UpdateOfferSubscription::ID => subscriptions(s, op, data),
        ListPools::ID => pools(s, data),
        _ => Err(ContractError::Route),
    }
}
