//! Transactional Email v1alpha1 reviews. HTTP only; no SMTP, DNS or SNS client.
use super::*;
use crate::control::transactional_email::v1alpha1::api::*;
use crate::identity::{Region, ResourceId};
use crate::wire::{json::Kind as Json, scalar::Timestamp};

mod blocks;
mod domains;
mod messages;
mod mime;
mod project;
mod review;
mod send;
mod webhooks;
use review::review;
pub use review::{EmailReview, Envelope};

fn route(s: Subject<'_>, spec: &Spec) -> Result<()> {
    if spec.owner != 62
        || spec.service.as_str() != "transactional-email"
        || spec.version != ApiVersion::V1Alpha1
        || s.destination.locality() != Locality::Regional(Region::FrPar)
    {
        return Err(ContractError::Route);
    }
    spec.verify(s.destination)
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    route(s, spec)?;
    let op = spec.key;
    // The catalog has no customer data. Every other operation handles
    // addresses, DNS, settings, usage, dedicated IPs or delivery authority.
    if op == ListOffers::ID {
        return Ok(());
    }
    if !intent.sensitive {
        return Err(ContractError::Intent);
    }
    for f in s.fields {
        if matches!(f.part, Part::Null) {
            // No null reset semantics are documented for these operations.
            return Err(ContractError::Value);
        }
        if let Part::Array(items) = &f.part
            && matches!(
                f.field.name,
                "statuses" | "flags" | "status" | "event_types"
            )
        {
            check_set(items)?;
        }
    }
    match op {
        ListDomains::ID | ListOfferSubscriptions::ID | ListWebhooks::ID => {
            if s.account().project().is_some() && s.query("project_id").is_none()
                || s.account().project().is_none() && s.query("organization_id").is_none()
            {
                return Err(ContractError::Scope);
            }
        }
        _ => {
            project_id(s)?;
        }
    }
    match op {
        GetDomain::ID
        | GetEmail::ID
        | GetWebhook::ID
        | GetProjectConsumption::ID
        | GetProjectSettings::ID
        | ListPools::ID
        | ListOfferSubscriptions::ID => Ok(()),
        CreateDomain::ID
        | ListDomains::ID
        | CheckDomain::ID
        | RevokeDomain::ID
        | UpdateDomain::ID
        | GetDomainLastStatus::ID => domains::request(s, op),
        CreateEmail::ID => send::request(s),
        ListEmails::ID | GetStatistics::ID | CancelEmail::ID => messages::request(s, op),
        ListBlocklists::ID | BulkCreateBlocklists::ID | DeleteBlocklist::ID => {
            blocks::request(s, op)
        }
        ListWebhooks::ID
        | CreateWebhook::ID
        | UpdateWebhook::ID
        | DeleteWebhook::ID
        | ListWebhookEvents::ID => webhooks::request(s, op),
        UpdateOfferSubscription::ID | UpdateProjectSettings::ID => project::request(s, op),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    route(s, spec)?;
    let op = spec.key;
    match op {
        CreateDomain::ID
        | GetDomain::ID
        | ListDomains::ID
        | CheckDomain::ID
        | RevokeDomain::ID
        | UpdateDomain::ID
        | GetDomainLastStatus::ID => domains::response(s, op, data),
        CreateEmail::ID | ListEmails::ID | GetEmail::ID | CancelEmail::ID => {
            messages::response(s, op, data)
        }
        GetStatistics::ID => messages::statistics(data, true),
        ListBlocklists::ID | BulkCreateBlocklists::ID => blocks::response(s, op, data),
        GetWebhook::ID
        | ListWebhooks::ID
        | CreateWebhook::ID
        | UpdateWebhook::ID
        | ListWebhookEvents::ID => webhooks::response(s, op, data),
        UpdateOfferSubscription::ID
        | ListOfferSubscriptions::ID
        | ListOffers::ID
        | GetProjectConsumption::ID
        | GetProjectSettings::ID
        | UpdateProjectSettings::ID
        | ListPools::ID => project::response(s, op, data),
        // The two DELETEs accept only an empty 204, never JSON.
        _ => Err(ContractError::Route),
    }
}

fn project_id(s: Subject<'_>) -> Result<ProjectId<'_>> {
    s.account().project().ok_or(ContractError::Scope)
}

fn uuid(v: &Value) -> Result<()> {
    if !v.with_text(|t| ResourceId::new(t).is_ok())? {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn ownership(s: Subject<'_>, item: &Value, organization: bool) -> Result<()> {
    uuid(item.required("project_id")?)?;
    if organization {
        uuid(item.required("organization_id")?)?;
    }
    check_account(s.account(), item)
}

fn same(v: Observed<'_>, expected: &str) -> Result<()> {
    v.inspect(|value| value == expected)?
        .then_some(())
        .ok_or(ContractError::Scope)
}

fn observed(v: Observed<'_>, value: &Value) -> Result<()> {
    v.inspect(|text| equal(value, text))?
}

fn optional<'a>(v: &'a Value, key: &str) -> Result<Option<&'a Value>> {
    Ok(v.get(key)?.filter(|x| x.kind() != Json::Null))
}

fn instant(v: &Value, key: &str) -> Result<Option<Timestamp>> {
    optional(v, key)?
        .map(|t| Ok(t.with_text(Timestamp::parse)??))
        .transpose()
}

fn chronology(v: &Value, first: &str, last: &str) -> Result<()> {
    if let (Some(a), Some(b)) = (instant(v, first)?, instant(v, last)?)
        && a > b
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn text<'a>(s: Subject<'a>, name: &str) -> Result<&'a str> {
    s.get(name).ok_or(ContractError::Missing)?.text()
}

fn object<'a>(part: &'a Part<'a>) -> Result<&'a [Assigned<'a>]> {
    if let Part::Object(fields) = part {
        return Ok(fields);
    }
    Err(ContractError::Value)
}

fn member<'a>(fields: &'a [Assigned<'a>], name: &str) -> Option<&'a Part<'a>> {
    input::find(fields, Location::Body, name)
}

fn required<'a>(fields: &'a [Assigned<'a>], name: &str) -> Result<&'a str> {
    member(fields, name).ok_or(ContractError::Missing)?.text()
}

fn parts<'a>(s: Subject<'a>, key: &str) -> Result<&'a [Part<'a>]> {
    match s.get(key) {
        None => Ok(&[]),
        Some(Part::Array(items)) => Ok(items),
        _ => Err(ContractError::Value),
    }
}

fn flag(value: Option<&Part<'_>>) -> Result<Option<bool>> {
    match value {
        None => Ok(None),
        Some(Part::Bool(b)) => Ok(Some(*b)),
        _ => Err(ContractError::Value),
    }
}

fn line(value: &str, limit: usize) -> Result<()> {
    if value.len() > limit {
        return Err(ContractError::Limit);
    }
    if value.trim().is_empty()
        || value.contains(char::is_control)
        || value.contains(['\u{2028}', '\u{2029}'])
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn check_set(items: &[Part<'_>]) -> Result<()> {
    if items.is_empty() || items.len() > 32 {
        return Err(ContractError::Limit);
    }
    for (i, part) in items.iter().enumerate() {
        let v = part.text()?;
        if items.iter().take(i).any(|p| p.text() == Ok(v)) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn filtered(s: Subject<'_>, key: &str, actual: &Value) -> Result<()> {
    let allowed = parts(s, key)?;
    if !allowed.is_empty() && !allowed.iter().any(|item| echo(actual, item).is_ok()) {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn matches_if(s: Subject<'_>, key: &str, item: &Value, field: &str) -> Result<()> {
    if let Some(expected) = s.get(key) {
        echo(item.required(field)?, expected)?;
    }
    Ok(())
}

// Keep references only. Compare validated short IDs or enum names, never
// allocate a second unprotected copy of a response field.
fn unique(items: &[Value], key: Option<&str>, limit: usize) -> Result<()> {
    if items.len() > limit {
        return Err(ContractError::Limit);
    }
    let mut seen: alloc::vec::Vec<&Value> = alloc::vec::Vec::new();
    seen.try_reserve_exact(items.len())
        .map_err(|_| ContractError::Allocation)?;
    for item in items {
        let value = match key {
            Some(k) => item.required(k)?,
            None => item,
        };
        value.with_text(|v| -> Result<()> {
            line(v, 254)?;
            let pos = seen
                .binary_search_by(|prev| {
                    prev.with_text(|p| p.cmp(v))
                        .unwrap_or(core::cmp::Ordering::Equal)
                })
                .err()
                .ok_or(ContractError::Duplicate)?;
            seen.insert(pos, value);
            Ok(())
        })??;
    }
    Ok(())
}
