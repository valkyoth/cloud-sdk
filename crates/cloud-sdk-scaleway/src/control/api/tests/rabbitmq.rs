use super::*;
use crate::control::{messageq::v1alpha1::api as mq, rabbitmq::*};
use crate::identity::Region;
use crate::workflow::TaskState;
use ContractError::{Combination, Duplicate, Intent as Denied, Limit, Missing, Scope, Value};
use RabbitMqChange as Change;
use alloc::{format, string::String};
use cloud_sdk::async_resource::AsyncResourceStatus as State;

mod capacity;
mod credentials;
mod endpoint;
mod guards;

const BASE: &str = "/messageq/v1alpha1/regions/fr-par";
const DEP: &str = "33333333-3333-4333-8333-333333333333";
const EP: &str = "44444444-4444-4444-8444-444444444444";
const NET: &str = "55555555-5555-4555-8555-555555555555";
const OTHER: &str = "66666666-6666-4666-8666-666666666666";
const NODE: &str = "MESSAGEQ-DEDICATED-2C-8G";
const URL: &str = "amqps://broker.example.test:5671";
const VERSION: &str = "2.0";
const FIVE_GB: u64 = 5_000_000_000;
const PUBLIC: RabbitMqAccess<'_> = RabbitMqAccess::Public;
fn private_access() -> RabbitMqAccess<'static> {
    RabbitMqAccess::Private {
        project: ok(ProjectId::new(PROJECT)),
        network: NET,
        region: Region::FrPar,
        dhcp: true,
    }
}

fn review<O: Operation>(deployment: Option<&'static str>) -> RabbitMqReview<'static> {
    RabbitMqReview::for_operation::<O>(project(), Region::FrPar, deployment)
}

fn cx<'a>(choice: &'a RabbitMqReview<'a>) -> Case<'a> {
    Case {
        locality: Locality::Regional(Region::FrPar),
        account: project(),
        intent: Intent::default().rabbitmq(choice),
    }
}

fn protected<'a>(choice: &'a RabbitMqReview<'a>) -> Case<'a> {
    let case = cx(choice);
    Case {
        intent: case.intent.sensitive(),
        ..case
    }
}

fn endpoint(id: &str, public: bool) -> String {
    let choice = if public {
        String::from(r#""public":{}"#)
    } else {
        format!(r#""private_network":{{"private_network_id":"{NET}"}}"#)
    };
    format!(
        r#"{{"id":"{id}","region":"fr-par","srn":"srn://messageq.scw.eu/regions/fr-par/endpoints/{id}","services":[{{"name":"amqps","port":5671,"url":"{URL}"}}],{choice}}}"#
    )
}

fn deployment(status: &str, endpoints: &str) -> String {
    format!(
        r#"{{"id":"{DEP}","project_id":"{PROJECT}","organization_id":"{ORG}","name":"jobs","region":"fr-par","srn":"srn://messageq.scw.eu/regions/fr-par/deployments/{DEP}","tags":["blue"],"status":"{status}","node_count":1,"node_type":"{NODE}","version":"{VERSION}","volume":{{"type":"sbs_5k","size_bytes":"{FIVE_GB}"}},"endpoints":[{endpoints}],"created_at":"2025-01-01T10:00:00Z","updated_at":null}}"#
    )
}

fn active() -> String {
    deployment("ready", &endpoint(EP, true))
}

fn get(body: &str) -> Result<ControlResponse<mq::GetDeployment>> {
    Ok(cx(&review::<mq::GetDeployment>(Some(DEP))).exchange(
        mq::GetDeployment::request(DEP)?,
        Method::Get,
        &format!("{BASE}/deployments/{DEP}"),
        None,
        body,
    ))
}

fn page(collection: &str, item: &str) -> String {
    format!(r#"{{"{collection}":[{item}],"total_count":"1"}}"#)
}

fn one<O: Operation>(response: &ControlResponse<O>) {
    assert_eq!(response.page().map(Page::count), Some(1));
    assert_eq!(response.page().and_then(Page::total), Some(1));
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
fn deployment_inventory_and_regional_authority() -> Result<()> {
    use mq::{GetDeployment as Get, ListDeployments as List};
    let request = List::request()?
        .with(List::PAGE_SIZE, 2)?
        .with(List::PROJECT_ID, PROJECT)?
        .with(List::ORGANIZATION_ID, ORG)?
        .with(List::ORDER_BY, "created_at_desc")?
        .with(List::TAGS, &["blue", "green"])?
        .with(List::NAME, "job")?
        .with(List::PAGE, 1)?;
    let result = cx(&review::<List>(None)).exchange(request,Method::Get,
        &format!("{BASE}/deployments?organization_id={ORG}&project_id={PROJECT}&order_by=created_at_desc&page=1&page_size=2&tags=blue&tags=green&name=job"),
        None,&page("deployments",&active()));
    one(&result);
    let response = get(&active())?;
    assert_eq!(
        response.data()?.rabbitmq_state()?,
        TaskState::Known(State::Succeeded)
    );
    assert!(Get::route(Locality::Regional(Region::NlAms)).is_err());
    assert!(Get::route(Locality::Global).is_err());
    let request = Get::request(DEP)?;
    cx(&review::<Get>(None)).rejects(&request, Scope);
    cx(&review::<Get>(Some(OTHER))).rejects(&request, Scope);
    cx(&review::<List>(None)).rejects(&request, Denied);
    let wrong = RabbitMqReview::for_operation::<Get>(project(), Region::NlAms, Some(DEP));
    cx(&wrong).rejects(&request, Scope);
    let wrong = RabbitMqReview::for_operation::<Get>(org(), Region::FrPar, Some(DEP));
    cx(&wrong).rejects(&request, Scope);
    cx(&RabbitMqReview::default()).rejects(&request, Denied);
    let valid = review::<Get>(Some(DEP));
    let case = cx(&valid);
    Case {
        intent: case.intent.accept_contract(),
        ..case
    }
    .rejects(&request, Denied);
    cx(&review::<List>(None)).rejects(&List::request()?, Missing);
    cx(&review::<List>(None)).rejects(&List::request()?.with(List::PROJECT_ID, OTHER)?, Scope);
    Ok(())
}

#[test]
fn filters_and_server_identity_are_checked_per_row() -> Result<()> {
    use mq::{GetDeployment as Get, ListDeployments as List};
    let row = active();
    let choice = review::<Get>(Some(DEP));
    let case = cx(&choice);
    for (reply, error) in [
        (row.replace(DEP, OTHER), Scope),
        (row.replace(PROJECT, OTHER), Scope),
        (row.replace(ORG, OTHER), Scope),
        (row.replace("fr-par", "nl-ams"), Scope),
        (
            row.replace(
                &format!("deployments/{DEP}"),
                &format!("deployments/{OTHER}"),
            ),
            Scope,
        ),
        (row.replace("null", r#""2024-01-01T10:00:00Z""#), Value),
        (row.replace(r#""node_count":1"#, r#""node_count":0"#), Value),
        (
            row.replace(r#""node_count":1"#, r#""node_count":1,"node_amount":2"#),
            Combination,
        ),
        (row.replace(r#""node_count":1,"#, ""), Missing),
        (
            row.replace(r#""node_count":1"#, r#""node_count":2"#)
                .replace("5000000000", "18446744073709551615"),
            Limit,
        ),
        (row.replace(r#"["blue"]"#, r#"["blue","blue"]"#), Duplicate),
        (row.replacen('{', r#"{"password":"unexpected","#, 1), Value),
        (
            row.replacen('{', r#"{"extension":[{"password_hash":"unexpected"}],"#, 1),
            Value,
        ),
    ] {
        bad(case, Get::request(DEP)?, &reply, error);
    }
    let choice = review::<List>(None);
    let list = || List::request()?.with(List::PROJECT_ID, PROJECT);
    let case = cx(&choice);
    let filtered = list()?.with(List::TAGS, &["unmatched"])?;
    bad(case, filtered, &page("deployments", &row), Scope);
    bad(
        case,
        list()?.with(List::NAME, "absent")?,
        &page("deployments", &row),
        Scope,
    );
    bad(
        case,
        list()?,
        &page("deployments", &format!("{row},{row}")),
        Duplicate,
    );
    case.rejects(&list()?.with(List::PAGE_SIZE, 101)?, Limit);
    case.rejects(&list()?.with(List::PAGE, 0)?, Value);
    case.rejects(&list()?.with(List::TAGS, &["a", "a"])?, Duplicate);
    case.rejects(&list()?.with(List::TAGS, &["a"; 51])?, Limit);
    let scoped = RabbitMqReview::for_operation::<List>(org(), Region::FrPar, None);
    let org_case = Case {
        account: org(),
        ..cx(&scoped)
    };
    one(&org_case.exchange(
        List::request()?.with(List::ORGANIZATION_ID, ORG)?,
        Method::Get,
        &format!("{BASE}/deployments?organization_id={ORG}"),
        None,
        &page("deployments", &row),
    ));
    Ok(())
}

#[test]
fn nonterminal_and_future_states_do_not_imply_success() -> Result<()> {
    for (state, expected) in [
        ("creating", TaskState::Known(State::Running)),
        ("initializing", TaskState::Known(State::Running)),
        ("upgrading", TaskState::Known(State::Running)),
        ("locked", TaskState::Unknown),
        ("deleting", TaskState::Unknown),
        ("future", TaskState::Unknown),
        ("ready", TaskState::Unknown),
        ("error", TaskState::Known(State::Failed)),
    ] {
        let response = get(&deployment(state, ""))?;
        assert_eq!(response.data()?.rabbitmq_state()?, expected);
    }
    bad(
        cx(&review::<mq::GetDeployment>(Some(DEP))),
        mq::GetDeployment::request(DEP)?,
        &active().replace("node_count", "node_amount"),
        Combination,
    );
    Ok(())
}

#[test]
fn update_and_deletion_cannot_share_a_review() -> Result<()> {
    use mq::{DeleteDeployment as Delete, UpdateDeployment as Patch};
    let previous = get(&active())?;
    let current = previous.data()?;
    let edit = Change::Edit {
        name: Some("jobs-2"),
        tags: Some(&[]),
    };
    let choice = review::<Patch>(Some(DEP)).current(&current).change(edit);
    let case = cx(&choice);
    let request = || {
        Patch::request(DEP)?
            .with(Patch::NAME, "jobs-2")?
            .with(Patch::TAGS, &[])
    };
    let url = format!("{BASE}/deployments/{DEP}");
    let result = active()
        .replace("jobs", "jobs-2")
        .replace("[\"blue\"]", "[]");
    let _ = case.exchange(
        request()?,
        Method::Patch,
        &url,
        Some(r#"{"name":"jobs-2","tags":[]}"#),
        &result,
    );
    case.rejects(&Patch::request(DEP)?.with_null(Patch::NAME)?, Denied);
    case.rejects(
        &Patch::request(DEP)?
            .with(Patch::NAME, "jobs-2")?
            .with_null(Patch::TAGS)?,
        Value,
    );
    case.rejects(&Patch::request(DEP)?.with(Patch::NAME, "jobs-2")?, Denied);
    case.rejects(&Patch::request(DEP)?.with(Patch::NAME, "other")?, Denied);
    let none = choice.change(Change::Edit {
        name: None,
        tags: None,
    });
    cx(&none).rejects(&Patch::request(DEP)?, Missing);
    bad(case, request()?, &active(), Scope);
    let delete = review::<Delete>(Some(DEP)).change(Change::Delete { name: "jobs" });
    case.rejects(&Delete::request(DEP)?, Denied);
    cx(&delete).rejects(&Delete::request(DEP)?, Denied);
    cx(&delete
        .current(&current)
        .change(Change::Delete { name: "wrong" }))
    .rejects(&Delete::request(DEP)?, Scope);
    let _ = cx(&delete.current(&current)).exchange(
        Delete::request(DEP)?,
        Method::Delete,
        &url,
        None,
        &active().replace("ready", "deleting"),
    );
    for state in [
        "locked",
        "creating",
        "deleting",
        "unknown_status",
        "new_state",
    ] {
        let observation = get(&active().replace("ready", state))?;
        let view = observation.data()?;
        cx(&delete.current(&view)).rejects(&Delete::request(DEP)?, Denied);
        cx(&choice.current(&view)).rejects(&request()?, Denied);
    }
    Ok(())
}
