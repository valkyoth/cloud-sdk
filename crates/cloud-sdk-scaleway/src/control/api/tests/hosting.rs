use super::*;
use crate::control::{
    hosting::*,
    webhosting::v1::{backup as backups, hosting as api, offer as offers},
};
use crate::identity::Region;
use crate::workflow::TaskState;
use ContractError::{Combination, Duplicate, Intent as Denied, Limit, Missing, Scope, Value};
use HostingChange as Change;
use alloc::{format, string::String};
use cloud_sdk::async_resource::AsyncResourceStatus as State;

use crate::control::webhosting::v1::{
    database as db, dns, free_domain as free, ftp_account as ftp, mail_account as mail,
    website as site,
};
use HostingService as Service;

mod accounts;
mod credentials;
mod database;
mod domains;
mod lifecycle;
mod ordering;
mod records;
mod restore;
mod websites;

const BASE: &str = "/webhosting/v1/regions/fr-par";
const HOST: &str = "33333333-3333-4333-8333-333333333333";
const OFFER: &str = "44444444-4444-4444-8444-444444444444";
const OTHER: &str = "55555555-5555-4555-8555-555555555555";
const DASH: &str = "https://panel.example.test:2083";
const DOMAIN: &str = "store.example.test";
const MAIL: &str = "ops@example.test";
const USER: &str = "owner";
const PRICE: &str = r#"{"currency_code":"EUR","units":"2","nanos":0}"#;

fn review<O: Operation>(id: Option<&'static str>) -> HostingReview<'static> {
    HostingReview::for_operation::<O>(project(), Region::FrPar, id)
}

fn selected<'a, O: Operation>(
    current: &'a View<'a, api::Hosting>,
    change: Change<'a>,
) -> HostingReview<'a> {
    review::<O>(Some(HOST))
        .current(current, USER)
        .change(change)
}

fn manage<'a, O: Operation>(
    current: &'a View<'a, api::Hosting>,
    choice: Service<'a>,
) -> HostingReview<'a> {
    selected::<O>(current, Change::Service(choice))
}

fn cx<'a>(choice: &'a HostingReview<'a>) -> Case<'a> {
    Case {
        locality: Locality::Regional(Region::FrPar),
        account: project(),
        intent: Intent::default().hosting(choice),
    }
}

fn sensitive<'a>(choice: &'a HostingReview<'a>) -> Case<'a> {
    let case = cx(choice);
    Case {
        intent: case.intent.sensitive(),
        ..case
    }
}

fn page(collection: &str, row: &str) -> String {
    format!(r#"{{"{collection}":[{row}],"total_count":"1"}}"#)
}

fn one<O: Operation>(r: &ControlResponse<O>) {
    assert_eq!(r.page().map(Page::count), Some(1));
    assert_eq!(r.page().and_then(Page::total), Some(1));
}

fn summary() -> String {
    format!(
        r#"{{"id":"{HOST}","srn":"srn://webhosting.scw.eu/regions/fr-par/hostings/{HOST}","project_id":"{PROJECT}","region":"fr-par","created_at":"2025-01-01T00:00:00Z","updated_at":null,"status":"ready","protected":false,"domain":"{DOMAIN}","domain_info":{{"subdomain":"shop","custom_domain":{{"domain":"{DOMAIN}","domain_status":"valid","dns_status":"valid"}}}},"offer_name":"starter"}}"#
    )
}

fn offer() -> String {
    format!(
        r#"{{"id":"{OFFER}","name":"starter","region":"fr-par","available":true,"end_of_life":false,"control_panel_name":"cpanel","control_panels":[{{"name":"cpanel","available":true,"logo_url":"https://assets.example.test/panel","available_languages":["en_US","fr_FR"]}}],"billing_operation_path":"hosting/plan","price":{PRICE},"options":[{{"id":"disk","name":"storage_gb","min_value":1,"current_value":5,"max_value":20,"price":{PRICE}}}]}}"#
    )
}

fn active() -> String {
    summary().replacen('{',&format!(r#"{{"provider":"elements","user":{{"username":"{USER}","contact_email":"{MAIL}","one_time_password_b64":null}},"tags":["blue"],"offer":{},"platform":{{"hostname":"panel.example.test","number":7,"group_name":"default","ipv4":"192.0.2.1","ipv6":"2001:db8::1","control_panel":{{"name":"cpanel","urls":{{"dashboard":"{DASH}/","webmail":"https://mail.example.test/"}}}}}},"#,offer()),1)
}

fn get(result: &str) -> Result<ControlResponse<api::GetHosting>> {
    Ok(sensitive(&review::<api::GetHosting>(Some(HOST))).exchange(
        api::GetHosting::request(HOST)?,
        Method::Get,
        &format!("{BASE}/hostings/{HOST}"),
        None,
        result,
    ))
}

// The success fixtures independently fix every method, target, header and body.
// Here reuse only the prepared request to exercise malformed replies.
fn bad<O: Operation>(case: Case<'_>, request: Record<'_, O>, body: &str, error: ContractError) {
    let origin = case.client::<O>(&[]);
    let prepared = ok(origin.prepare(&request, case.intent));
    ok(prepared.inspect(|method, target, data| {
        let headers: &[RequestHeader<'_>] = if data.is_some() {
            &[
                RequestHeader::accept(MediaType::JSON),
                RequestHeader::content_type(ContentType::JSON),
            ]
        } else {
            &[RequestHeader::accept(MediaType::JSON)]
        };
        let expected = ExpectedRequest::new(method, ok(RequestTarget::new(target)))
            .with_body(data.unwrap_or_default())
            .with_headers(ok(RequestHeaders::new(headers)));
        let reply = ResponseFixture::success(ok(FixtureBody::new(body.as_bytes())))
            .with_content_type("application/json");
        let exchanges = [MockExchange::new(expected, reply)];
        let client = case.client::<O>(&exchanges);
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
        let mut attempt = ok(plan.authorize(CLOCK()));
        let mut bytes = [0; 8192];
        let mut scratch = [0; 1024];
        let result = attempt.execute_blocking(&client, &CLOCK, WALL, &mut bytes, &mut scratch);
        let Err(failure) = result else {
            unreachable!("{} accepted invalid response", O::ID)
        };
        assert!(
            matches!(failure,CallError::Decode(actual) if actual==error),
            "{}: {failure:?}; expected {error:?}",
            O::ID
        );
        assert!(client.transport.is_complete());
        assert_eq!(attempt.delivery(), crate::workflow::Delivery::Checked);
        assert!(bytes.iter().chain(&scratch).all(|b| *b == 0));
    }));
}

#[test]
fn inventory_filters_and_regional_binding() -> Result<()> {
    use api::{GetHosting as Get, ListHostings as List};
    let list = List::request()?
        .with(List::PROJECT_ID, PROJECT)?
        .with(List::ORGANIZATION_ID, ORG)?
        .with(List::DOMAIN, DOMAIN)?
        .with(List::SUBDOMAIN, "shop")?
        .with(List::PAGE, 1)?
        .with(List::PAGE_SIZE, 10)?
        .with(List::TAGS, &["blue", "prod"])?
        .with(List::STATUSES, &["ready", "delivering"])?
        .with(List::CONTROL_PANELS, &["cpanel", "plesk"])?
        .with(List::ORDER_BY, "created_at_desc")?;
    let result=cx(&review::<List>(None)).exchange(list,Method::Get,&format!("{BASE}/hostings?page=1&page_size=10&order_by=created_at_desc&tags=blue&tags=prod&statuses=ready&statuses=delivering&domain={DOMAIN}&project_id={PROJECT}&organization_id={ORG}&control_panels=cpanel&control_panels=plesk&subdomain=shop"),None,&page("hostings",&summary()));
    one(&result);
    for r in [Region::FrPar, Region::PlWaw, Region::NlAms] {
        let v = HostingReview::for_operation::<Get>(project(), r, Some(HOST));
        let result = Case {
            locality: Locality::Regional(r),
            ..sensitive(&v)
        }
        .exchange(
            Get::request(HOST)?,
            Method::Get,
            &format!("/webhosting/v1/regions/{}/hostings/{HOST}", r.as_str()),
            None,
            &active().replace("fr-par", r.as_str()),
        );
        assert_eq!(
            result.data()?.hosting_state()?,
            TaskState::Known(State::Succeeded)
        );
    }
    assert!(Get::route(Locality::Global).is_err());
    let wrong = HostingReview::for_operation::<Get>(org(), Region::FrPar, Some(HOST));
    let req = Get::request(HOST)?;
    sensitive(&wrong).rejects(&req, Scope);
    cx(&review::<Get>(Some(HOST))).rejects(&req, Denied);
    sensitive(&review::<Get>(Some(OTHER))).rejects(&req, Scope);
    let intent = review::<Get>(Some(HOST));
    let case = sensitive(&intent);
    Case {
        intent: case.intent.accept_contract(),
        ..case
    }
    .rejects(&req, Denied);
    let region = HostingReview::for_operation::<Get>(project(), Region::NlAms, Some(HOST));
    sensitive(&region).rejects(&req, Scope);
    let scoped = review::<List>(None);
    let list = cx(&scoped);
    list.rejects(&List::request()?, Missing);
    let query = || List::request()?.with(List::PROJECT_ID, PROJECT);
    list.rejects(&query()?.with(List::PAGE_SIZE, 101)?, Limit);
    list.rejects(&query()?.with(List::PAGE, 0)?, Value);
    list.rejects(&query()?.with(List::TAGS, &["tag", "tag"])?, Duplicate);
    list.rejects(&query()?.with(List::STATUSES, &["unknown_status"])?, Denied);
    bad(
        list,
        query()?.with(List::STATUSES, &["locked"])?,
        &page("hostings", &summary()),
        Scope,
    );
    bad(
        list,
        query()?,
        &page("hostings", &format!("{},{}", summary(), summary())),
        Duplicate,
    );
    Ok(())
}

#[test]
fn individual_identity_and_unresolved_states() -> Result<()> {
    use api::GetHosting as Get;
    let selected = review::<Get>(Some(HOST));
    for (reply, error) in [
        (active().replace(HOST, OTHER), Scope),
        (active().replace(PROJECT, OTHER), Scope),
        (active().replace("fr-par", "nl-ams"), Scope),
        (
            active().replace(&format!("hostings/{HOST}"), &format!("hostings/{OTHER}")),
            Scope,
        ),
        (active().replace("192.0.2.1", "300.0.0.1"), Value),
        (
            active().replace("updated_at\":null", r#"updated_at":"2024-01-01T00:00:00Z""#),
            Value,
        ),
        (active().replace(DASH, "http://panel.example.test"), Value),
        (active().replacen(DOMAIN, "wrong.example.test", 1), Scope),
    ] {
        bad(sensitive(&selected), Get::request(HOST)?, &reply, error);
    }
    for (state, expected) in [
        ("updating", TaskState::Known(State::Running)),
        ("migrating", TaskState::Known(State::Running)),
        ("payment_pending", TaskState::Known(State::Running)),
        ("payment_failed", TaskState::Known(State::Failed)),
        ("locked", TaskState::Unknown),
        ("deleting", TaskState::Unknown),
        ("future", TaskState::Unknown),
    ] {
        assert_eq!(
            get(&active().replace("ready", state))?
                .data()?
                .hosting_state()?,
            expected
        );
    }
    assert_eq!(
        get(&summary())?.data()?.hosting_state()?,
        TaskState::Unknown
    );
    Ok(())
}
