use super::*;
use crate::control::execute::{Delivery, ExecuteError, Resolution};
use cloud_sdk::{operation::ExecutionPermitError, transport::DeliveryPhase};
use mq::{
    CreateEndpoint as Add, EndpointSpec, EndpointSpecPrivateNetworkDetails as Private,
    ListDeployments as List,
};

#[test]
fn cancellation_spends_even_an_unpolled_billable_attachment() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    let choice = review::<Add>(Some(DEP))
        .current(&current)
        .change(Change::AddEndpoint(private_access()));
    let private = Private::object()?.with(Private::PRIVATE_NETWORK_ID, NET)?;
    let spec = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &private)?;
    let request = Add::request(DEP, &spec)?;
    let case = cx(&choice);
    let client = case.client::<Add>(&[]);
    let prepared = client.prepare(&request, case.intent)?;
    let mut storage = PlanStorage::new();
    assert!(
        prepared
            .review(decision(Risk::Mutation), &mut storage)
            .is_err()
    );
    for local in [true, false] {
        let mut plan = ok(prepared.review(decision(Risk::BillableMutation), &mut storage));
        let mut attempt = ok(plan.authorize(CLOCK()));
        let mut bytes = [1; 512];
        let mut headers = [1; 512];
        if local {
            drop(attempt.execute_local_async(&client, &CLOCK, WALL, &mut bytes, &mut headers));
        } else {
            drop(attempt.execute_async(&client, &CLOCK, WALL, &mut bytes, &mut headers));
        }
        assert!(bytes.iter().chain(&headers).all(|b| *b == 0));
        assert_eq!(
            attempt.delivery(),
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        ok(attempt.reconcile(Resolution::Partial));
        assert_eq!(
            attempt.delivery(),
            Delivery::Reconciled(Resolution::Partial)
        );
        assert!(matches!(
            attempt.execute_blocking(&client, &CLOCK, WALL, &mut bytes, &mut headers),
            Err(CallError::Execute(ExecuteError::Authorization(
                ExecutionPermitError::Spent
            )))
        ));
        assert!(plan.authorize(CLOCK()).is_err());
        assert!(client.transport.is_complete());
    }
    Ok(())
}

#[test]
fn pages_never_exceed_the_explicit_window_or_change_scope() -> Result<()> {
    let choice = review::<List>(None);
    let case = cx(&choice);
    let query = || {
        List::request()?
            .with(List::PROJECT_ID, PROJECT)?
            .with(List::PAGE, 2)?
            .with(List::PAGE_SIZE, 2)
    };
    let reply = page("deployments", &active());
    bad(case, query()?, &reply, Value);
    let second = case.exchange(
        query()?,
        Method::Get,
        &format!("{BASE}/deployments?project_id={PROJECT}&page=2&page_size=2"),
        None,
        &reply.replace("\"1\"", "\"3\""),
    );
    assert_eq!(second.page().and_then(Page::total), Some(3));
    bad(case, query()?, r#"{"deployments":[]}"#, Missing);
    bad(
        case,
        query()?,
        &page("deployments", &active().replace(PROJECT, OTHER)).replace("\"1\"", "\"3\""),
        Scope,
    );
    case.rejects(&query()?.with(List::TAGS, &[])?, Value);
    let unaffiliated =
        RabbitMqReview::for_operation::<List>(AccountScope::Unscoped, Region::FrPar, None);
    Case {
        account: AccountScope::Unscoped,
        ..cx(&unaffiliated)
    }
    .rejects(&List::request()?, Scope);
    Ok(())
}

#[test]
fn editing_only_tags_cannot_resize_the_deployment() -> Result<()> {
    use mq::UpdateDeployment as Patch;
    let source = get(&active())?;
    let current = source.data()?;
    let choice = review::<Patch>(Some(DEP))
        .current(&current)
        .change(Change::Edit {
            name: None,
            tags: Some(&["green"]),
        });
    let case = cx(&choice);
    let request = || Patch::request(DEP)?.with(Patch::TAGS, &["green"]);
    let green = active().replace("blue", "green");
    let _ = case.exchange(
        request()?,
        Method::Patch,
        &format!("{BASE}/deployments/{DEP}"),
        Some(r#"{"tags":["green"]}"#),
        &green,
    );
    for changed in [
        green.replace(NODE, "other"),
        green.replace("jobs", "renamed"),
        green.replace(VERSION, "3.0"),
        green.replace("sbs_5k", "sbs_15k"),
        green.replace("5000000000", "9000000000"),
        green.replace(r#""node_count":1"#, r#""node_count":3"#),
    ] {
        bad(case, request()?, &changed, Scope);
    }
    Ok(())
}
