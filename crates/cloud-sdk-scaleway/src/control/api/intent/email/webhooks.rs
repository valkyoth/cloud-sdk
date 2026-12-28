use super::*;
use crate::identity::{MessagingArn, MessagingResource};

fn topic(arn: MessagingArn<'_>, project: &str) -> Result<()> {
    if !matches!(arn.resource(), MessagingResource::Topic(_)) || arn.project().as_str() != project {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn bind<'a>(s: Subject<'_>, source: &'a ControlResponse<GetWebhook>) -> Result<View<'a, Webhook>> {
    let hook = source.data()?;
    same(hook.get(Webhook::ID)?.required()?, text(s, "webhook_id")?)?;
    same(
        hook.get(Webhook::PROJECT_ID)?.required()?,
        project_id(s)?.as_str(),
    )?;
    if let Some(org) = s.account().organization() {
        same(
            hook.get(Webhook::ORGANIZATION_ID)?.required()?,
            org.as_str(),
        )?;
    }
    if let Some(id) = s.query("domain_id") {
        same(hook.get(Webhook::DOMAIN_ID)?.required()?, id.text()?)?;
    }
    Ok(hook)
}

fn disclosure(
    s: Subject<'_>,
    current: Option<&View<'_, Webhook>>,
    target: MessagingArn<'_>,
    events: &[&str],
) -> Result<()> {
    topic(target, project_id(s)?.as_str())?;
    if events.is_empty() || events.len() > 32 {
        return Err(ContractError::Limit);
    }
    for (i, event) in events.iter().enumerate() {
        if *event == "unknown_type"
            || !WebhookEvent::TYPE_.choices().contains(event)
            || events.iter().take(i).any(|p| p == event)
        {
            return Err(ContractError::Value);
        }
    }
    if let Some(value) = s.get("sns_arn") {
        if value.text()? != target.as_str() {
            return Err(ContractError::Scope);
        }
    } else {
        let old = current.ok_or(ContractError::Missing)?;
        same(old.get(Webhook::SNS_ARN)?.required()?, target.as_str())?;
    }
    if s.get("event_types").is_some() {
        let items = parts(s, "event_types")?;
        if items.len() != events.len()
            || !items
                .iter()
                .all(|e| e.text().is_ok_and(|v| events.contains(&v)))
        {
            return Err(ContractError::Intent);
        }
    } else {
        let old = current.ok_or(ContractError::Missing)?;
        let items = old.get(Webhook::EVENT_TYPES)?.required()?;
        if items.len() != events.len() {
            return Err(ContractError::Intent);
        }
        for item in items.iter() {
            if !item?.inspect(|v| events.contains(&v))? {
                return Err(ContractError::Intent);
            }
        }
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, op: &str) -> Result<()> {
    if op == ListWebhooks::ID {
        if s.query("domain_id").is_some() {
            domains::filter(s)?;
        }
        return Ok(());
    }
    if let Some(name) = s.get("name") {
        line(name.text()?, 255)?;
    }
    match (op, review(s)?) {
        (
            CreateWebhook::ID,
            EmailReview::Publish {
                domain,
                topic,
                events,
            },
        ) => {
            domains::active(&domains::bind(s, domain)?)?;
            disclosure(s, None, topic, events)
        }
        (
            UpdateWebhook::ID,
            EmailReview::ChangeWebhook {
                current,
                topic,
                events,
            },
        ) => {
            if !s.fields.iter().any(|f| f.field.location == Location::Body) {
                return Err(ContractError::Missing);
            }
            disclosure(s, Some(&bind(s, current)?), topic, events)
        }
        (DeleteWebhook::ID, EmailReview::DeleteWebhook(source))
        | (ListWebhookEvents::ID, EmailReview::Events(source)) => bind(s, source).map(|_| ()),
        _ => Err(ContractError::Intent),
    }
}

fn linked(hook: &View<'_, Webhook>, item: &Value) -> Result<()> {
    for field in [
        Webhook::DOMAIN_ID,
        Webhook::PROJECT_ID,
        Webhook::ORGANIZATION_ID,
    ] {
        let expected = item.required(field.name())?;
        observed(hook.get(field)?.required()?, expected)?;
    }
    Ok(())
}

fn events(s: Subject<'_>, data: &Value) -> Result<()> {
    let EmailReview::Events(source) = review(s)? else {
        return Err(ContractError::Intent);
    };
    let hook = bind(s, source)?;
    let items = data.required("webhook_events")?.array()?;
    unique(items, Some("id"), 100)?;
    for item in items {
        uuid(item.required("id")?)?;
        matches_if(s, "webhook_id", item, "webhook_id")?;
        linked(&hook, item)?;
        chronology(item, "created_at", "updated_at")?;
        for (filter, key) in [("event_types", "type"), ("statuses", "status")] {
            let value = item.required(key)?;
            value.with_text(|v| line(v, 128))??;
            filtered(s, filter, value)?;
        }
        if let Some(id) = optional(item, "email_id")? {
            uuid(id)?;
        }
        matches_if(s, "email_id", item, "email_id")?;
        // The locked event data is a string with no schema for its contents.
        // Never reinterpret it as a new email, destination or callback.
        item.required("data")?.with_text(|v| {
            if v.trim().is_empty() {
                return Err(ContractError::Missing);
            }
            messages::details(v, 65_536)
        })??;
    }
    Ok(())
}

fn webhook(s: Subject<'_>, op: &str, item: &Value) -> Result<()> {
    ownership(s, item, true)?;
    uuid(item.required("id")?)?;
    uuid(item.required("domain_id")?)?;
    matches_if(s, "webhook_id", item, "id")?;
    matches_if(s, "domain_id", item, "domain_id")?;
    matches_if(s, "name", item, "name")?;
    item.required("name")?.with_text(|v| line(v, 255))??;
    chronology(item, "created_at", "updated_at")?;
    let events = item.required("event_types")?.array()?;
    unique(events, None, 32)?;
    let arn = item.required("sns_arn")?;
    arn.with_text(|v| {
        let parsed = MessagingArn::parse(v).map_err(|_| ContractError::Value)?;
        item.required("project_id")?
            .with_text(|project| topic(parsed, project))?
    })??;
    if matches!(op, CreateWebhook::ID | UpdateWebhook::ID) {
        let (target, approved) = match review(s)? {
            EmailReview::Publish {
                topic,
                events,
                domain,
            } => {
                let current = domains::bind(s, domain)?;
                observed(
                    current.get(Domain::ORGANIZATION_ID)?.required()?,
                    item.required("organization_id")?,
                )?;
                (topic, events)
            }
            EmailReview::ChangeWebhook {
                topic,
                events,
                current,
            } => {
                let old = bind(s, current)?;
                linked(&old, item)?;
                if s.get("name").is_none() {
                    observed(old.get(Webhook::NAME)?.required()?, item.required("name")?)?;
                }
                (topic, events)
            }
            _ => return Err(ContractError::Intent),
        };
        equal(arn, target.as_str())?;
        if events.len() != approved.len() {
            return Err(ContractError::Scope);
        }
        for event in events {
            if !event.with_text(|v| approved.contains(&v))? {
                return Err(ContractError::Scope);
            }
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        ListWebhookEvents::ID => events(s, data),
        ListWebhooks::ID => {
            let hooks = data.required("webhooks")?.array()?;
            unique(hooks, Some("id"), 100)?;
            for item in hooks {
                webhook(s, op, item)?;
            }
            Ok(())
        }
        _ => webhook(s, op, data),
    }
}
