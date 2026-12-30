//! Organization and report contracts.
use super::*;
use crate::{
    control::{audit_trail::v1alpha1::api as adt, environmental_footprint::v1alpha1::user as env},
    identity::{BucketName, Region, ResourceId},
};
use alloc::{format, string::String};
mod alerts;
mod exports;
mod footprint;

const EVENT: &str = "33333333-3333-4333-8333-333333333333";
const WHEN: &str = "2026-01-10T00:00:00Z";
const TRAIL: &str = "/audit-trail/v1alpha1/regions/fr-par";
const HERE: Locality = Locality::Regional(Region::FrPar);

fn scoped() -> Case<'static> {
    Case {
        locality: HERE,
        intent: Intent::default().sensitive(),
        ..Case::default()
    }
}

fn review<O: Operation>(change: AuditChange<'_>) -> AuditReview<'_> {
    ok(AuditReview::new::<O>(
        ok(OrganizationId::new(ORG)),
        HERE,
        change,
    ))
}

fn change<'a>(change: &'a AuditReview<'a>) -> Case<'a> {
    Case {
        intent: Intent::default().sensitive().audit(change),
        ..scoped()
    }
}

fn base() -> String {
    format!(r#""id":"{EVENT}","organization_id":"{ORG}","recorded_at":"{WHEN}""#)
}

fn list_path(collection: &str) -> String {
    format!("{TRAIL}/{collection}?organization_id={ORG}")
}

#[test]
fn three_views_of_tenant_events_have_distinct_paths_and_cursors() -> Result<()> {
    let shared = base();
    let simple = format!(r#"{{"events":[{{{shared}}}],"next_page_token":null}}"#);
    let _ = scoped().exchange(
        adt::ListSystemEvents::request(ORG)?,
        Method::Get,
        &list_path("system-events"),
        None,
        &simple,
    );
    let _ = scoped().exchange(
        adt::ListAuthenticationEvents::request(ORG)?,
        Method::Get,
        &list_path("authentication-events"),
        None,
        &simple,
    );
    let _ = scoped().exchange(
        adt::ListCombinedEvents::request(ORG)?,
        Method::Get,
        &list_path("combined-events"),
        None,
        &format!(r#"{{"events":[{{"auth":{{{shared}}}}}],"next_page_token":"next"}}"#),
    );
    let path = list_path("last-events-overview");
    let _ = scoped().exchange(
        adt::GetLastEventsOverview::request(ORG)?,
        Method::Get,
        &path,
        None,
        &format!(r#"{{"last_events":[{{{shared}}}]}}"#),
    );
    Ok(())
}

#[test]
fn contract_signature_events_use_the_account_resource_filter() -> Result<()> {
    use adt::ListEvents as List;
    let kind = "account_contract_signature";
    let request = List::request(ORG)?.with(List::RESOURCE_TYPE, kind)?;
    let data = format!(
        r#"{{"events":[{{{},"resources":[{{"id":"{PROJECT}","resource_type":"{kind}"}}]}}],"next_page_token":null}}"#,
        base()
    );
    let _ = scoped().exchange(
        request,
        Method::Get,
        &format!("{}&resource_type={kind}", list_path("events")),
        None,
        &data,
    );
    let folder = || List::request(ORG)?.with(List::RESOURCE_TYPE, "account_folder");
    let path = format!("{}&resource_type=account_folder", list_path("events"));
    let data = format!(
        r#"{{"events":[{{{},"resources":[{{"id":"{PROJECT}","resource_type":"account_folder","account_folder_info":{{}}}}]}}],"next_page_token":null}}"#,
        base()
    );
    let _ = scoped().exchange(folder()?, Method::Get, &path, None, &data);
    let mixed = data.replace(
        r#""account_folder_info":{}"#,
        r#""account_folder_info":{},"account_project_info":{}"#,
    );
    scoped().rejects_body(&folder()?, &path, &mixed);
    Ok(())
}

#[test]
fn selected_project_and_utc_interval_are_bound_to_actual_events() -> Result<()> {
    use adt::ListEvents as List;
    let case = Case {
        account: project(),
        ..scoped()
    };
    let request = || {
        List::request(ORG)?
            .with(List::PROJECT_ID, PROJECT)?
            .with(List::METHOD_NAME, "lookup")?
            .with(List::STATUS, 200)?
            .with(List::RECORDED_AFTER, WHEN)?
            .with(List::RECORDED_BEFORE, "2026-01-11T00:00:00Z")?
            .with(List::ORDER_BY, "recorded_at_asc")?
            .with(List::PAGE_SIZE, 2)?
            .with(List::PAGE_TOKEN, "a/b=")?
            .with(List::SOURCE_IP, "192.0.2.1")
    };
    let path = format!(
        "{TRAIL}/events?project_id={PROJECT}&organization_id={ORG}&method_name=lookup&status=200&recorded_after=2026-01-10T00%3A00%3A00Z&recorded_before=2026-01-11T00%3A00%3A00Z&order_by=recorded_at_asc&page_size=2&page_token=a%2Fb%3D&source_ip=192.0.2.1"
    );
    let event = format!(
        r#"{{{},"project_id":"{PROJECT}","method_name":"lookup","status_code":200,"source_ip":"192.0.2.1"}}"#,
        base()
    );
    let reply = format!(r#"{{"events":[{event}],"next_page_token":null}}"#);
    let response = case.exchange(request()?, Method::Get, &path, None, &reply);
    assert!(!format!("{response:?}").contains(EVENT));
    assert!(response.page().is_some());
    for bad in [
        reply.replace(ORG, PROJECT),
        reply.replace(PROJECT, ORG),
        reply.replace(WHEN, "2026-01-09T23:59:59Z"),
        reply.replace("lookup", "other"),
        reply.replace("200", "201"),
        reply.replace("192.0.2.1", "192.0.2.2"),
        reply.replace(&event, &format!("{event},{event}")),
    ] {
        case.rejects_body(&request()?, &path, &bad);
    }
    Ok(())
}

#[test]
fn event_selection_cannot_expand_project_or_interval_implicitly() -> Result<()> {
    use ContractError::{Limit, Scope, Value};
    use adt::ListEvents as List;
    let only = Case {
        account: project(),
        ..scoped()
    };
    only.rejects(&List::request(ORG)?, Scope);
    only.rejects(&adt::ListSystemEvents::request(ORG)?, Scope);
    only.rejects(&adt::ListCombinedEvents::request(ORG)?, Scope);
    scoped().rejects(&List::request(ORG)?.with(List::STATUS, 99)?, Value);
    scoped().rejects(
        &List::request(ORG)?.with(List::SOURCE_IP, "example.invalid")?,
        Value,
    );
    for (end, err) in [
        (WHEN, Value),
        ("2026-01-09T20:00:00Z", Value),
        ("2026-02-10T00:00:00.001Z", Limit),
    ] {
        scoped().rejects(
            &List::request(ORG)?
                .with(List::RECORDED_AFTER, WHEN)?
                .with(List::RECORDED_BEFORE, end)?,
            err,
        );
    }
    for event in [r#"{}"#, r#"{"api":{},"auth":{}}"#, r#"{"system":null}"#] {
        scoped().rejects_body(
            &adt::ListCombinedEvents::request(ORG)?,
            &list_path("combined-events"),
            &format!(r#"{{"events":[{event}],"next_page_token":null}}"#),
        );
    }
    Ok(())
}

#[test]
fn non_paginated_references_do_not_silently_truncate() -> Result<()> {
    let path = list_path("products");
    let reply = r#"{"products":[{"name":"instance"}],"total_count":1}"#;
    let _ = scoped().exchange(
        adt::ListProducts::request(ORG)?,
        Method::Get,
        &path,
        None,
        reply,
    );
    scoped().rejects_body(
        &adt::ListProducts::request(ORG)?,
        &path,
        &reply.replace("1", "2"),
    );
    let _ = scoped().exchange(
        adt::RetrieveAvailableFieldsForCustomAlertRules::request(ORG)?,
        Method::Get,
        &list_path("custom-alert-rule-fields"),
        None,
        r#"{"fields":[{"name":"region"}],"total_count":1}"#,
    );
    Ok(())
}
