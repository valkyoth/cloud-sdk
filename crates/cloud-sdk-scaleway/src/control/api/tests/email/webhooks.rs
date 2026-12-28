use super::*;

const TOPIC: &str = "arn:scw:sns:fr-par:project-11111111-1111-4111-8111-111111111111:receipts";
const UPDATED: &str = "arn:scw:sns:fr-par:project-11111111-1111-4111-8111-111111111111:delivery";
const EVENTS: &[&str] = &["email_dropped", "email_spam"];

fn hook() -> String {
    format!(
        r#"{{"id":"{HOOK}","domain_id":"{DOMAIN}","project_id":"{PROJECT}","organization_id":"{ORG}","name":"orders","event_types":["email_spam","email_dropped"],"sns_arn":"{TOPIC}"}}"#
    )
}

fn current() -> Result<ControlResponse<GetWebhook>> {
    Ok(cx().exchange(
        GetWebhook::request(HOOK)?,
        Method::Get,
        &format!("{BASE}/webhooks/{HOOK}"),
        None,
        &hook(),
    ))
}

#[test]
fn explicit_publication_and_project_scoped_listing() -> Result<()> {
    let source = read_domain("checked")?;
    let evidence = EmailReview::Publish {
        domain: &source,
        topic: ok(MessagingArn::parse(TOPIC)),
        events: EVENTS,
    };
    let path = format!("{BASE}/webhooks");
    let payload = format!(
        r#"{{"domain_id":"{DOMAIN}","project_id":"{PROJECT}","name":"orders","event_types":["email_dropped","email_spam"],"sns_arn":"{TOPIC}"}}"#
    );
    let req = CreateWebhook::request(DOMAIN, PROJECT, "orders", EVENTS, TOPIC)?;
    cx().rejects(&req, ContractError::Intent);
    for bad in [
        hook().replace(TOPIC, UPDATED),
        hook().replace(DOMAIN, OTHER),
        hook().replace("email_dropped", "blocklist_created"),
    ] {
        rejected(
            approved(&evidence),
            &req,
            Method::Post,
            &path,
            Some(&payload),
            &bad,
        )?;
    }
    let _ = approved(&evidence).exchange(req, Method::Post, &path, Some(&payload), &hook());
    let list = ListWebhooks::request()?
        .with(ListWebhooks::DOMAIN_ID, DOMAIN)?
        .with(ListWebhooks::PROJECT_ID, PROJECT)?
        .with(ListWebhooks::PAGE_SIZE, 10)?
        .with(ListWebhooks::ORDER_BY, "created_at_desc")?;
    let result = approved(&EmailReview::Domain(&source)).exchange(
        list,
        Method::Get,
        &format!(
            "{path}?order_by=created_at_desc&page_size=10&project_id={PROJECT}&domain_id={DOMAIN}"
        ),
        None,
        &format!(r#"{{"webhooks":[{}],"total_count":"1"}}"#, hook()),
    );
    assert_eq!(result.page().map(Page::count), Some(1));
    Ok(())
}

#[test]
fn partial_and_complete_patch_bind_effective_disclosure() -> Result<()> {
    let source = current()?;
    let path = format!("{BASE}/webhooks/{HOOK}");
    let review = EmailReview::ChangeWebhook {
        current: &source,
        topic: ok(MessagingArn::parse(TOPIC)),
        events: EVENTS,
    };
    let rename = UpdateWebhook::request(HOOK)?.with(UpdateWebhook::NAME, "alerts")?;
    approved(&review).rejects(&UpdateWebhook::request(HOOK)?, ContractError::Missing);
    approved(&review).rejects(
        &UpdateWebhook::request(HOOK)?.with_null(UpdateWebhook::SNS_ARN)?,
        ContractError::Value,
    );
    approved(&review).rejects(
        &UpdateWebhook::request(HOOK)?.with(UpdateWebhook::SNS_ARN, UPDATED)?,
        ContractError::Scope,
    );
    approved(&review).rejects(
        &UpdateWebhook::request(HOOK)?.with(UpdateWebhook::EVENT_TYPES, &["email_spam"])?,
        ContractError::Intent,
    );
    approved(&review).rejects(
        &UpdateWebhook::request(HOOK)?.with(UpdateWebhook::EVENT_TYPES, &[])?,
        ContractError::Limit,
    );
    let changed = hook().replace("orders", "alerts");
    rejected(
        approved(&review),
        &rename,
        Method::Patch,
        &path,
        Some(r#"{"name":"alerts"}"#),
        &changed.replace(TOPIC, UPDATED),
    )?;
    let _ = approved(&review).exchange(
        rename,
        Method::Patch,
        &path,
        Some(r#"{"name":"alerts"}"#),
        &changed,
    );
    let change = EmailReview::ChangeWebhook {
        current: &source,
        topic: ok(MessagingArn::parse(UPDATED)),
        events: &["email_delivered"],
    };
    let _ = approved(&change).exchange(
        UpdateWebhook::request(HOOK)?
            .with(UpdateWebhook::SNS_ARN, UPDATED)?
            .with(UpdateWebhook::NAME, "alerts")?
            .with(UpdateWebhook::EVENT_TYPES, &["email_delivered"])?,
        Method::Patch,
        &path,
        Some(&format!(
            r#"{{"name":"alerts","event_types":["email_delivered"],"sns_arn":"{UPDATED}"}}"#
        )),
        &changed
            .replace(TOPIC, UPDATED)
            .replace(r#""email_spam","email_dropped""#, r#""email_delivered""#),
    );
    approved(&review).rejects(&DeleteWebhook::request(HOOK)?, ContractError::Intent);
    let remove = EmailReview::DeleteWebhook(&source);
    approved(&remove).rejects(&DeleteWebhook::request(OTHER)?, ContractError::Scope);
    let _ = approved(&remove).exchange(
        DeleteWebhook::request(HOOK)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn topic_must_not_be_a_queue_subscription_or_cross_project_resource() -> Result<()> {
    let source = read_domain("checked")?;
    let path = format!("{BASE}/webhooks/{HOOK}");
    for bad in [
        TOPIC.replace("sns", "sqs"),
        TOPIC.replace(PROJECT, OTHER),
        format!("{TOPIC}:{OTHER}"),
    ] {
        let review = EmailReview::Publish {
            domain: &source,
            topic: ok(MessagingArn::parse(&bad)),
            events: EVENTS,
        };
        approved(&review).rejects(
            &CreateWebhook::request(DOMAIN, PROJECT, "orders", EVENTS, &bad)?,
            ContractError::Scope,
        );
        rejected(
            cx(),
            &GetWebhook::request(HOOK)?,
            Method::Get,
            &path,
            None,
            &hook().replace(TOPIC, &bad),
        )?;
    }
    for bad in [TOPIC.replace("scw", "aws"), "https://example.test/".into()] {
        rejected(
            cx(),
            &GetWebhook::request(HOOK)?,
            Method::Get,
            &path,
            None,
            &hook().replace(TOPIC, &bad),
        )?;
    }
    let evidence = EmailReview::Publish {
        domain: &source,
        topic: ok(MessagingArn::parse(TOPIC)),
        events: EVENTS,
    };
    approved(&evidence).rejects(
        &CreateWebhook::request(
            DOMAIN,
            PROJECT,
            "orders",
            &["email_spam", "email_spam"],
            TOPIC,
        )?,
        ContractError::Duplicate,
    );
    approved(&evidence).rejects(
        &CreateWebhook::request(DOMAIN, PROJECT, "orders", &["unknown_type"], TOPIC)?,
        ContractError::Intent,
    );
    approved(&evidence).rejects(
        &CreateWebhook::request(DOMAIN, PROJECT, "orders", &["novel"], TOPIC)?,
        ContractError::Value,
    );
    Ok(())
}

#[test]
fn webhook_history_binds_event_identity_filters_and_private_payload() -> Result<()> {
    let current = current()?;
    let evidence = EmailReview::Events(&current);
    let list = ListWebhookEvents::request(HOOK)?
        .with(ListWebhookEvents::ORDER_BY, "created_at_asc")?
        .with(ListWebhookEvents::PAGE, 1)?
        .with(ListWebhookEvents::PAGE_SIZE, 2)?
        .with(ListWebhookEvents::EMAIL_ID, EMAIL)?
        .with(ListWebhookEvents::EVENT_TYPES, EVENTS)?
        .with(ListWebhookEvents::STATUSES, &["sent", "failed"])?
        .with(ListWebhookEvents::PROJECT_ID, PROJECT)?
        .with(ListWebhookEvents::ORGANIZATION_ID, ORG)?
        .with(ListWebhookEvents::DOMAIN_ID, DOMAIN)?;
    let path = format!(
        "{BASE}/webhooks/{HOOK}/events?order_by=created_at_asc&page=1&page_size=2&email_id={EMAIL}&event_types=email_dropped&event_types=email_spam&statuses=sent&statuses=failed&project_id={PROJECT}&organization_id={ORG}&domain_id={DOMAIN}"
    );
    let payload = format!(
        r#"{{"total_count":1,"webhook_events":[{{"id":"{OTHER}","webhook_id":"{HOOK}","organization_id":"{ORG}","project_id":"{PROJECT}","domain_id":"{DOMAIN}","type":"email_spam","status":"sent","data":"{{\"rcpt\":\"{TO}\"}}","email_id":"{EMAIL}"}}]}}"#
    );
    cx().rejects(&list, ContractError::Intent);
    approved(&evidence).rejects(
        &ListWebhookEvents::request(HOOK)?.with(ListWebhookEvents::DOMAIN_ID, OTHER)?,
        ContractError::Scope,
    );
    for bad in [
        payload.replace(EMAIL, BLOCK),
        payload.replace(HOOK, BLOCK),
        payload.replace(DOMAIN, BLOCK),
        payload.replace(ORG, BLOCK),
        payload.replace(PROJECT, BLOCK),
        payload.replace("email_spam", "email_queued"),
        payload.replace("sent", "sending"),
        payload.replace(TO, r#"\u0000"#),
    ] {
        rejected(approved(&evidence), &list, Method::Get, &path, None, &bad)?;
    }
    let page = approved(&evidence).exchange(list, Method::Get, &path, None, &payload);
    assert_eq!(page.page().and_then(Page::total), Some(1));
    let events = page
        .data()?
        .get(ListWebhookEventsResponse::WEBHOOK_EVENTS)?
        .required()?;
    let event = events.iter().next().ok_or(ContractError::Missing)??;
    assert!(
        event
            .get(WebhookEvent::DATA)?
            .required()?
            .inspect(|s| s.contains(TO))?
    );
    Ok(())
}

#[test]
fn unknown_event_can_be_observed_but_cannot_approve_publication() -> Result<()> {
    let source = cx().exchange(
        GetWebhook::request(HOOK)?,
        Method::Get,
        &format!("{BASE}/webhooks/{HOOK}"),
        None,
        &hook().replace("email_dropped", "next_event"),
    );
    let review = EmailReview::ChangeWebhook {
        current: &source,
        topic: ok(MessagingArn::parse(TOPIC)),
        events: &["email_spam", "next_event"],
    };
    approved(&review).rejects(
        &UpdateWebhook::request(HOOK)?.with(UpdateWebhook::NAME, "review")?,
        ContractError::Value,
    );
    let known = EmailReview::ChangeWebhook {
        current: &source,
        topic: ok(MessagingArn::parse(TOPIC)),
        events: EVENTS,
    };
    approved(&known).rejects(
        &UpdateWebhook::request(HOOK)?.with(UpdateWebhook::NAME, "review")?,
        ContractError::Intent,
    );
    Ok(())
}
