use super::*;
use crate::control::iam::v1alpha1::api::*;
use crate::identity::ResourceId;
use alloc::format;

mod groups;
mod ssh;
mod users;

const USER: &str = "33333333-3333-4333-8333-333333333333";
const APP: &str = "44444444-4444-4444-8444-444444444444";
const GROUP: &str = "55555555-5555-4555-8555-555555555555";
const OTHER: &str = "66666666-6666-4666-8666-666666666666";

fn rid(id: &str) -> ResourceId<'_> {
    ok(ResourceId::new(id))
}

fn read() -> Case<'static> {
    Case {
        intent: Intent::default().sensitive(),
        ..Case::default()
    }
}

fn review(change: IamChange<'_>) -> Case<'_> {
    Case {
        intent: read()
            .intent
            .iam_change(ok(OrganizationId::new(ORG)), change),
        ..read()
    }
}

/// Exercise a committed HTTP 200 whose payload cannot be accepted as success.
pub(super) fn rejected_exchange<O: Operation>(
    cx: Case<'_>,
    request: &Record<'_, O>,
    method: Method,
    path: &str,
    json: &str,
    reply: &str,
    expected_error: ContractError,
) {
    let headers = [
        RequestHeader::accept(MediaType::JSON),
        RequestHeader::content_type(ContentType::JSON),
    ];
    let expected = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
        .with_body(json.as_bytes())
        .with_headers(ok(RequestHeaders::new(&headers)));
    let received = ResponseFixture::success(ok(FixtureBody::new(reply.as_bytes())))
        .with_content_type("application/json");
    let cases = [MockExchange::new(expected, received)];
    for mode in 0..3 {
        let client = cx.client::<O>(&cases);
        let prepared = ok(client.prepare(request, cx.intent));
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
        let mut run = ok(plan.authorize(CLOCK()));
        let mut body = [0; 4096];
        let mut headers = [0; 1024];
        let result = match mode {
            0 => run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers),
            1 => send(run.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
            _ => ready(run.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
        };
        assert!(matches!(result,Err(CallError::Decode(error)) if error == expected_error));
        assert_eq!(run.delivery(), crate::control::execute::Delivery::Checked);
        assert!(
            run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
        assert!(client.transport.is_complete());
    }
}

pub(super) fn rejected_reply<O: Operation>(
    cx: Case<'_>,
    request: &Record<'_, O>,
    response: &str,
    expected: ContractError,
) {
    let client = cx.client::<O>(&[]);
    let _prepared = ok(client.prepare(request, cx.intent));
    let subject = intent::Subject {
        destination: client.destination(),
        fields: &request.values,
        invoice_currency: None,
    };
    let data = ok(crate::wire::json::decode(response.as_bytes(), 4096));
    let result =
        super::super::validation::response(<O::Output as schema::Sealed>::definition(), &data)
            .and_then(|()| subject.check_result(&O::SPEC, &data));
    assert_eq!(result, Err(expected), "{}", O::ID);
}

#[test]
fn applications() -> Result<()> {
    let reply = format!(r#"{{"id":"{APP}","organization_id":"{ORG}","name":"runner"}}"#);
    let create = CreateApplication::request("runner", ORG)?;
    read().rejects(&create, ContractError::Intent);
    let new = review(IamChange::CreateApplication("runner")).exchange(
        create,
        Method::Post,
        "/iam/v1alpha1/applications",
        Some(&format!(r#"{{"name":"runner","organization_id":"{ORG}"}}"#)),
        &reply,
    );
    assert!(
        new.data()?
            .get(Application::ID)?
            .required()?
            .inspect(|s| s == APP)?
    );
    let path = format!("/iam/v1alpha1/applications/{APP}");
    let _get = read().exchange(
        GetApplication::request(APP)?,
        Method::Get,
        &path,
        None,
        &reply,
    );
    let _edit = review(IamChange::UpdateApplication(rid(APP))).exchange(
        UpdateApplication::request(APP)?.with(UpdateApplication::TAGS, &["ops"])?,
        Method::Patch,
        &path,
        Some(r#"{"tags":["ops"]}"#),
        &reply,
    );
    let list = ListApplications::request()?
        .with(ListApplications::ORGANIZATION_ID, ORG)?
        .with(ListApplications::APPLICATION_IDS, &[APP])?;
    let page = read().exchange(
        list,
        Method::Get,
        &format!("/iam/v1alpha1/applications?organization_id={ORG}&application_ids={APP}"),
        None,
        &format!(r#"{{"applications":[{reply}],"total_count":1}}"#),
    );
    assert_eq!(page.page().and_then(Page::total), Some(1));
    let _delete = review(IamChange::DeleteApplication(rid(APP))).exchange(
        DeleteApplication::request(APP)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn decisions_do_not_accumulate_across_products() -> Result<()> {
    let app = DeleteApplication::request(APP)?;
    let iam = review(IamChange::DeleteApplication(rid(APP)));
    let contract = crate::control::account::v3::contract::CreateContractSignature::request(
        "global", "terms", false, ORG,
    )?;
    let approval = iam.intent.accept_contract();
    Case {
        intent: approval,
        ..iam
    }
    .rejects(&app, ContractError::Intent);
    Case {
        intent: approval.iam_change(
            ok(OrganizationId::new(ORG)),
            IamChange::DeleteApplication(rid(APP)),
        ),
        ..iam
    }
    .rejects(&contract, ContractError::Intent);
    Ok(())
}

#[test]
fn scoped_application_permissions() -> Result<()> {
    Case::default().rejects(&GetApplication::request(APP)?, ContractError::Intent);
    read().rejects(&ListApplications::request()?, ContractError::Missing);
    let list = ListApplications::request()?
        .with(ListApplications::ORGANIZATION_ID, ORG)?
        .with(ListApplications::APPLICATION_IDS, &[APP])?;
    rejected_reply(
        read(),
        &list,
        &format!(r#"{{"applications":[{{"id":"{OTHER}","organization_id":"{ORG}"}}]}}"#),
        ContractError::Scope,
    );
    Case {
        account: project(),
        ..read()
    }
    .rejects(&GetApplication::request(APP)?, ContractError::Scope);
    review(IamChange::DeleteApplication(rid(OTHER)))
        .rejects(&DeleteApplication::request(APP)?, ContractError::Intent);
    let cx = review(IamChange::UpdateApplication(rid(APP)));
    cx.rejects(&UpdateApplication::request(APP)?, ContractError::Missing);
    cx.rejects(
        &UpdateApplication::request(APP)?.with_null(UpdateApplication::NAME)?,
        ContractError::Value,
    );
    cx.rejects(
        &UpdateApplication::request(APP)?.with(UpdateApplication::NAME, &"a".repeat(65))?,
        ContractError::Limit,
    );
    cx.rejects(
        &UpdateApplication::request(APP)?.with(UpdateApplication::DESCRIPTION, &"a".repeat(201))?,
        ContractError::Limit,
    );
    cx.rejects(
        &UpdateApplication::request(APP)?.with(UpdateApplication::TAGS, &["x"; 11])?,
        ContractError::Limit,
    );
    cx.rejects(
        &UpdateApplication::request(APP)?.with(UpdateApplication::TAGS, &["dup", "dup"])?,
        ContractError::Duplicate,
    );
    Ok(())
}
