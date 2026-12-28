use super::*;
use UpdateProjectSettingsRequestUpdatePeriodicReport as Report;

const CATALOG: &str = r#"{"offers":[{"name":"essential","commitment_period":null,"sla":99},{"name":"scale","commitment_period":"86400s","sla":99.9,"max_domains":4}],"total_count":"2"}"#;

fn subscribe() -> String {
    format!(
        r#"{{"organization_id":"{ORG}","project_id":"{PROJECT}","offer_name":"scale","sla":99.9,"subscribed_at":"{SINCE}","cancellation_available_at":"{UNTIL}"}}"#
    )
}

#[test]
fn public_catalog_but_separately_approved_billable_change() -> Result<()> {
    let public = Case {
        account: AccountScope::Unscoped,
        intent: Intent::default(),
        ..cx()
    };
    let path = format!("{BASE}/offers");
    for bad in [
        CATALOG.replace("86400s", "-1s"),
        CATALOG.replace("99.9", "101"),
        CATALOG.replace("essential", "scale"),
        CATALOG.replace(r#""2""#, r#""1""#),
    ] {
        rejected(
            public,
            &ListOffers::request()?,
            Method::Get,
            &path,
            None,
            &bad,
        )?;
    }
    let catalog = public.exchange(ListOffers::request()?, Method::Get, &path, None, CATALOG);
    assert!(catalog.page().is_none());
    let review = |commitment| EmailReview::Subscribe {
        project: project_id(),
        catalog: &catalog,
        name: "scale",
        commitment,
    };
    let change = UpdateOfferSubscription::request(PROJECT, "scale")?;
    cx().rejects(&change, ContractError::Intent);
    approved(&review(None)).rejects(&change, ContractError::Intent);
    approved(&review(Some(Duration::parse("60s")?))).rejects(&change, ContractError::Intent);
    let approve = review(Some(Duration::parse("86400s")?));
    let case = approved(&approve);
    case.rejects(
        &UpdateOfferSubscription::request(PROJECT, "essential")?,
        ContractError::Intent,
    );
    let client = case.client::<UpdateOfferSubscription>(&[]);
    let prepared = client.prepare(&change, case.intent)?;
    let mut storage = PlanStorage::new();
    for wrong in [Risk::BillableMutation, Risk::Destructive, Risk::Mutation] {
        assert!(prepared.review(decision(wrong), &mut storage).is_err());
    }
    let path = format!("{BASE}/offer-subscriptions");
    let payload = format!(r#"{{"project_id":"{PROJECT}","name":"scale"}}"#);
    for bad in [
        subscribe().replace(PROJECT, OTHER),
        subscribe().replace("scale", "essential"),
        subscribe().replace(UNTIL, "2026-02-01T04:05:06Z"),
        subscribe().replace(UNTIL, "2026-03-02T04:05:06.000000001Z"),
    ] {
        rejected(case, &change, Method::Patch, &path, Some(&payload), &bad)?;
    }
    let _ = case.exchange(change, Method::Patch, &path, Some(&payload), &subscribe());
    Ok(())
}

#[test]
fn offer_sentinels_are_typed_and_never_accepted_as_subscription_limits() -> Result<()> {
    let public = Case {
        account: AccountScope::Unscoped,
        intent: Intent::default(),
        ..cx()
    };
    let path = format!("{BASE}/offers");
    let listing = r#"{"offers":[{"name":"scale","max_domains":-1,"max_webhooks_per_domain":-1,"max_custom_blocklists_per_domain":-1,"commitment_period":"0s"}],"total_count":1}"#;
    let reply = public.exchange(ListOffers::request()?, Method::Get, &path, None, listing);
    let offers = reply.data()?.get(ListOffersResponse::OFFERS)?.required()?;
    let offer = offers.iter().next().ok_or(ContractError::Missing)??;
    for field in [
        Offer::MAX_DOMAINS,
        Offer::MAX_WEBHOOKS_PER_DOMAIN,
        Offer::MAX_CUSTOM_BLOCKLISTS_PER_DOMAIN,
    ] {
        let name = field.name();
        assert_eq!(offer.get(field)?.required()?, -1);
        let bad = listing.replace(&format!(r#""{name}":-1"#), &format!(r#""{name}":-2"#));
        public.rejects_body(&ListOffers::request()?, &path, &bad);
        let subscription = subscribe().replace(r#""sla""#, &format!(r#""{name}":-1,"sla""#));
        let subscriptions =
            format!(r#"{{"offer_subscriptions":[{subscription}],"total_count":1}}"#);
        cx().rejects_body(
            &ListOfferSubscriptions::request()?
                .with(ListOfferSubscriptions::PROJECT_ID, PROJECT)?,
            &format!("{BASE}/offer-subscriptions?project_id={PROJECT}"),
            &subscriptions,
        );
    }
    for field in ["included_monthly_emails", "max_dedicated_ips"] {
        public.rejects_body(
            &ListOffers::request()?,
            &path,
            &listing.replace("max_domains", field),
        );
    }
    Ok(())
}

#[test]
fn subscriptions_have_exactly_one_explicit_scope() -> Result<()> {
    let list = ListOfferSubscriptions::request;
    cx().rejects(&list()?, ContractError::Combination);
    cx().rejects(
        &list()?
            .with(ListOfferSubscriptions::PROJECT_ID, PROJECT)?
            .with(ListOfferSubscriptions::ORGANIZATION_ID, ORG)?,
        ContractError::Combination,
    );
    cx().rejects(
        &list()?.with(ListOfferSubscriptions::ORGANIZATION_ID, ORG)?,
        ContractError::Scope,
    );
    let base = format!("{BASE}/offer-subscriptions");
    let reply = format!(
        r#"{{"offer_subscriptions":[{}],"total_count":1}}"#,
        subscribe()
    );
    let page = cx().exchange(
        list()?
            .with(ListOfferSubscriptions::PAGE, 1)?
            .with(ListOfferSubscriptions::OFFER_NAME, "scale")?
            .with(ListOfferSubscriptions::PROJECT_ID, PROJECT)?,
        Method::Get,
        &format!("{base}?page=1&offer_name=scale&project_id={PROJECT}"),
        None,
        &reply,
    );
    assert_eq!(page.page().and_then(Page::total), Some(1));
    let _ = Case {
        account: org(),
        ..cx()
    }
    .exchange(
        list()?.with(ListOfferSubscriptions::ORGANIZATION_ID, ORG)?,
        Method::Get,
        &format!("{base}?organization_id={ORG}"),
        None,
        &reply,
    );
    Ok(())
}

const WEEKLY: &str = r#"{"periodic_report":{"enabled":false,"frequency":"weekly","sending_hour":9,"sending_day":3}}"#;

#[test]
fn report_schedule_uses_effective_frequency_and_explicit_delivery() -> Result<()> {
    let path = format!("{BASE}/project/{PROJECT}/settings");
    let current = cx().exchange(
        GetProjectSettings::request(PROJECT)?,
        Method::Get,
        &path,
        None,
        WEEKLY,
    );
    let review = EmailReview::Reports {
        project: project_id(),
        current: &current,
        enabled: true,
    };
    let report = Report::object()?
        .with(Report::ENABLED, true)?
        .with(Report::FREQUENCY, "monthly")?
        .with(Report::SENDING_HOUR, 0)?
        .with(Report::SENDING_DAY, 28)?;
    let req = UpdateProjectSettings::request(PROJECT, &report)?;
    cx().rejects(&req, ContractError::Intent);
    approved(&EmailReview::Reports {
        project: project_id(),
        current: &current,
        enabled: false,
    })
    .rejects(&req, ContractError::Intent);
    let payload = r#"{"periodic_report":{"enabled":true,"frequency":"monthly","sending_hour":0,"sending_day":28}}"#;
    rejected(
        approved(&review),
        &req,
        Method::Patch,
        &path,
        Some(payload),
        WEEKLY,
    )?;
    let _ = approved(&review).exchange(req, Method::Patch, &path, Some(payload), payload);
    let partial = EmailReview::Reports {
        project: project_id(),
        current: &current,
        enabled: false,
    };
    let case = approved(&partial);
    case.rejects(
        &UpdateProjectSettings::request(PROJECT, &Report::object()?)?,
        ContractError::Missing,
    );
    for bad in [
        Report::object()?.with_null(Report::ENABLED)?,
        Report::object()?.with(Report::FREQUENCY, "unknown_frequency")?,
        Report::object()?.with(Report::SENDING_DAY, 8)?,
        Report::object()?.with(Report::SENDING_DAY, 0)?,
        Report::object()?.with(Report::SENDING_HOUR, 24)?,
        Report::object()?
            .with(Report::FREQUENCY, "monthly")?
            .with(Report::SENDING_DAY, 29)?,
        Report::object()?
            .with(Report::FREQUENCY, "daily")?
            .with(Report::SENDING_DAY, 1)?,
    ] {
        case.rejects(
            &UpdateProjectSettings::request(PROJECT, &bad)?,
            ContractError::Value,
        );
    }
    let change = Report::object()?.with(Report::SENDING_DAY, 7)?;
    let _ = case.exchange(
        UpdateProjectSettings::request(PROJECT, &change)?,
        Method::Patch,
        &path,
        Some(r#"{"periodic_report":{"sending_day":7}}"#),
        &WEEKLY.replace(":3", ":7"),
    );
    Ok(())
}

#[test]
fn consumption_and_pool_addresses_are_sensitive_and_bound_to_paris() -> Result<()> {
    let raw = format!(
        r#"{{"project_id":"{PROJECT}","domains_count":1,"dedicated_ips_count":1,"monthly_emails_count":7,"webhooks_count":2,"custom_blocklists_count":1}}"#
    );
    let req = GetProjectConsumption::request(PROJECT)?;
    let path = format!("{BASE}/project-consumption?project_id={PROJECT}");
    rejected(
        cx(),
        &req,
        Method::Get,
        &path,
        None,
        &raw.replace(":7", ":-1"),
    )?;
    let result = cx().exchange(req, Method::Get, &path, None, &raw);
    assert_eq!(
        result
            .data()?
            .get(ProjectConsumption::MONTHLY_EMAILS_COUNT)?
            .required()?,
        7
    );
    let list = ListPools::request(PROJECT)?.with(ListPools::PAGE_SIZE, 1000)?;
    let path = format!("{BASE}/pools?page_size=1000&project_id={PROJECT}");
    let payload = format!(
        r#"{{"total_count":"1","pools":[{{"project_id":"{PROJECT}","status":"ready","details":null,"zone":"fr-par-2","ips":["192.0.2.18","2001:db8::1"],"reverse":"out.example.test."}}]}}"#
    );
    Case {
        intent: Intent::default(),
        ..cx()
    }
    .rejects(&list, ContractError::Intent);
    for bad in [
        payload.replace(PROJECT, ORG),
        payload.replace("fr-par-2", "nl-ams-2"),
        payload.replace("192.0.2.18", "192.0.2.900"),
        payload.replace("2001:db8::1", "192.0.2.18"),
    ] {
        rejected(cx(), &list, Method::Get, &path, None, &bad)?;
    }
    let result = cx().exchange(list, Method::Get, &path, None, &payload);
    assert_eq!(result.page().map(Page::count), Some(1));
    Ok(())
}
