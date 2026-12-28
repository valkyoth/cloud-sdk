use super::*;
use crate::control::execute::{Delivery, ExecuteError, Resolution};
use cloud_sdk::{operation::ExecutionPermitError, transport::DeliveryPhase};

const ORDER: MetalOrder<'static> = MetalOrder {
    name: "node",
    offer_id: OFFER,
    options: &[],
    period: None,
    available: 2,
    batch: &[],
    protected: false,
    installation: None,
    user_data: false,
};
const BATCH: MetalOrder<'static> = MetalOrder {
    batch: &["web-1", "web-2"],
    ..ORDER
};
pub(super) const INSTALL: MetalInstall<'static> = MetalInstall {
    os_id: OS,
    hostname: "web-1",
    ssh_keys: &[KEY],
    disks: &[],
    credentials: false,
    user_data: false,
    network_boot: None,
};

fn create() -> Result<Record<'static, bm::CreateServer>> {
    bm::CreateServer::request(OFFER, "node", "lab")?.with(bm::CreateServer::PROJECT_ID, PROJECT)
}

#[test]
fn single_order_with_nested_install_and_commitment() -> Result<()> {
    let order = MetalOrder {
        options: &[OPTION],
        period: Some("one_month"),
        protected: true,
        installation: Some(&INSTALL),
        user_data: true,
        ..ORDER
    };
    let setup = bm::CreateServerRequestInstall::object()?
        .with(bm::CreateServerRequestInstall::OS_ID, OS)?
        .with(bm::CreateServerRequestInstall::HOSTNAME, "web-1")?
        .with(bm::CreateServerRequestInstall::SSH_KEY_IDS, &[KEY])?;
    let request = create()?
        .with(bm::CreateServer::TAGS, &["prod"])?
        .with(bm::CreateServer::INSTALL, &setup)?
        .with(bm::CreateServer::OPTION_IDS, &[OPTION])?
        .with(bm::CreateServer::PROTECTED, true)?
        .with(bm::CreateServer::USER_DATA, b"data")?
        .with(bm::CreateServer::COMMITMENT_PERIOD, "one_month")?;
    let body = format!(
        r#"{{"offer_id":"{OFFER}","project_id":"{PROJECT}","name":"node","description":"lab","tags":["prod"],"install":{{"os_id":"{OS}","hostname":"web-1","ssh_key_ids":["{KEY}"]}},"option_ids":["{OPTION}"],"protected":true,"user_data":"ZGF0YQ==","commitment_period":"one_month"}}"#
    );
    let response = cx(&review::<bm::CreateServer>(&[]).change(Change::Order(&order))).exchange(
        request,
        Method::Post,
        &format!("{BM}/servers"),
        Some(&body),
        &server("ordered", r#","protected":true"#),
    );
    assert_eq!(
        response.data()?.metal_state(MetalGoal::Ready)?,
        TaskState::Known(State::Running)
    );
    Ok(())
}

fn common(
    zone: &'static str,
    project: &'static str,
) -> Result<Record<'static, bm::CreateServerRequest>> {
    bm::CreateServerRequest::object(zone, OFFER, "node", "lab")?
        .with(bm::CreateServerRequest::PROJECT_ID, project)
}

#[test]
fn batch_partial_success_is_not_correlated_by_array_index() -> Result<()> {
    type Config = bm::BatchCreateServersRequestServerConfig;
    let common = common("fr-par-1", PROJECT)?;
    let first = Config::object()?.with(Config::HOSTNAME, "web-1")?;
    let second = Config::object()?
        .with(Config::HOSTNAME, "web-2")?
        .with(Config::DESCRIPTION, "svc")?
        .with(Config::TAGS, &["app"])?;
    let pair = [&first, &second];
    let request = bm::BatchCreateServers::request(&common, &pair)?;
    let body = format!(
        r#"{{"common_configuration":{{"zone":"fr-par-1","offer_id":"{OFFER}","project_id":"{PROJECT}","name":"node","description":"lab"}},"servers":[{{"hostname":"web-1"}},{{"hostname":"web-2","description":"svc","tags":["app"]}}]}}"#
    );
    let item = server(
        "error",
        r#","install":{"hostname":"web-2","status":"error"}"#,
    );
    let review = review::<bm::BatchCreateServers>(&[]).change(Change::Order(&BATCH));
    let result = cx(&review).exchange(
        request,
        Method::Post,
        &format!("{BM}/batch-create-servers"),
        Some(&body),
        &format!(r#"{{"servers":[{item}]}}"#),
    );
    assert!(result.data()?.metal_host("web-1")?.is_none());
    let resolved = result.data()?.metal_host("web-2")?.ok_or(Missing)?;
    assert_eq!(
        resolved.metal_state(MetalGoal::Ready)?,
        TaskState::Known(State::Failed)
    );
    for (second, error) in [
        (item.clone(), Duplicate),
        (item.replace(SERVER, OTHER), Duplicate),
        (item.replace(SERVER, OTHER).replace("web-2", "web-3"), Scope),
    ] {
        bad(
            cx(&review),
            bm::BatchCreateServers::request(&common, &pair)?,
            &format!(r#"{{"servers":[{item},{second}]}}"#),
            error,
        );
    }
    Ok(())
}

#[test]
fn batch_scope_capacity_and_selection_are_checked_before_ordering() -> Result<()> {
    type Config = bm::BatchCreateServersRequestServerConfig;
    let first = Config::object()?.with(Config::HOSTNAME, "web-1")?;
    let second = Config::object()?.with(Config::HOSTNAME, "web-2")?;
    let pair = [&first, &second];
    let approved = review::<bm::BatchCreateServers>(&[]).change(Change::Order(&BATCH));
    for config in [common("fr-par-2", PROJECT)?, common("fr-par-1", OTHER)?] {
        cx(&approved).rejects(&bm::BatchCreateServers::request(&config, &pair)?, Scope);
    }
    let config = common("fr-par-1", PROJECT)?;
    cx(&approved).rejects(&bm::BatchCreateServers::request(&config, &[])?, Missing);
    cx(&approved).rejects(
        &bm::BatchCreateServers::request(&config, &[&second, &first])?,
        Denied,
    );
    let reduced = MetalOrder {
        available: 1,
        ..BATCH
    };
    cx(&approved.change(Change::Order(&reduced)))
        .rejects(&bm::BatchCreateServers::request(&config, &pair)?, Limit);
    let repeated = MetalOrder {
        batch: &["web-1", "web-1"],
        ..BATCH
    };
    cx(&approved.change(Change::Order(&repeated))).rejects(
        &bm::BatchCreateServers::request(&config, &[&first, &first])?,
        Duplicate,
    );
    let single = review::<bm::CreateServer>(&[]).change(Change::Order(&ORDER));
    cx(&single).rejects(
        &create()?.with(bm::CreateServer::OPTION_IDS, &[OPTION])?,
        Denied,
    );
    cx(&single).rejects(
        &create()?.with(bm::CreateServer::COMMITMENT_PERIOD, "one_month")?,
        Denied,
    );
    cx(&single).rejects(
        &create()?.with(bm::CreateServer::USER_DATA, b"data")?,
        Denied,
    );
    Ok(())
}

#[test]
fn reserved_order_is_spent_after_cancellation_even_before_first_poll() -> Result<()> {
    let approval = review::<bm::CreateServer>(&[]).change(Change::Order(&ORDER));
    let cx = cx(&approval);
    let request = create()?;
    let client = cx.client::<bm::CreateServer>(&[]);
    let prepared = client.prepare(&request, cx.intent)?;
    let mut storage = PlanStorage::new();
    assert!(
        prepared
            .review(decision(Risk::Mutation), &mut storage)
            .is_err()
    );
    let mut unchecked = decision(Risk::BillableMutation);
    if let Decision::Confirm { ref mut remote, .. } = unchecked {
        *remote = RemoteState::Unchecked;
    }
    assert!(prepared.review(unchecked, &mut storage).is_err());
    for local in [true, false] {
        let mut plan = ok(prepared.review(decision(Risk::BillableMutation), &mut storage));
        let mut attempt = ok(plan.authorize(CLOCK()));
        let mut body = [1; 128];
        let mut headers = [1; 128];
        if local {
            drop(attempt.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        } else {
            drop(attempt.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        }
        assert_eq!(
            attempt.delivery(),
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        ok(attempt.reconcile(Resolution::NotApplied));
        assert!(matches!(
            attempt.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers),
            Err(CallError::Execute(ExecuteError::Authorization(
                ExecutionPermitError::Spent
            )))
        ));
        assert!(plan.authorize(CLOCK()).is_err());
    }
    Ok(())
}
