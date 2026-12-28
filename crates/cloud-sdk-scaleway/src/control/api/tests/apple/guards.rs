use super::*;
use crate::control::execute::{Delivery, PlanError, Resolution};
use crate::workflow::WorkflowError;
use ContractError::{
    Combination, Duplicate, Intent as Denied, Limit, Missing, Scope, Value as Invalid,
};
use cloud_sdk::transport::DeliveryPhase;

#[test]
fn billable_decision_must_cover_the_actual_approved_order() -> Result<()> {
    let typ = offer()?;
    let request = CreateServer::request("studio", PROJECT, "M2-M")?;
    let evidence = review::<CreateServer>(&[])
        .names(&["studio"])
        .lease(lease(&typ)?);
    let cx = approved(&evidence);
    let client = cx.client::<CreateServer>(&[]);
    let prepared = client.prepare(&request, cx.intent)?;
    let mut storage = PlanStorage::new();
    for (currency, scale, expected, maximum) in [
        ("USD", 2, 100, 120),
        ("EUR", 3, 100, 120),
        ("EUR", 2, 99, 120),
        ("EUR", 2, 100, 121),
    ] {
        let mut wrong = decision(CreateServer::RISK);
        let Decision::Confirm { approval, .. } = &mut wrong else {
            return Err(Denied);
        };
        *approval = Approval::BillableMutation(ok(PlanCost::new(
            ok(CurrencyCode::new(currency)),
            scale,
            expected,
            maximum,
        )));
        assert!(matches!(
            prepared.review(wrong, &mut storage),
            Err(PlanError::Workflow(WorkflowError::WrongApproval))
        ));
    }
    for risk in [
        Risk::Read,
        Risk::BillableRead,
        Risk::Mutation,
        Risk::BillableDestructive,
    ] {
        assert!(prepared.review(decision(risk), &mut storage).is_err());
    }
    for state in [
        RemoteState::NoChange,
        RemoteState::Unchecked,
        RemoteState::Unsatisfied,
    ] {
        let mut wrong = decision(CreateServer::RISK);
        let Decision::Confirm { remote, .. } = &mut wrong else {
            return Err(Denied);
        };
        *remote = state;
        assert!(prepared.review(wrong, &mut storage).is_err());
    }
    assert!(
        prepared
            .review(decision(CreateServer::RISK), &mut storage)
            .is_ok()
    );
    Ok(())
}

#[test]
fn canceled_order_is_not_retryable_even_before_poll() -> Result<()> {
    let typ = offer()?;
    let evidence = review::<CreateServer>(&[])
        .names(&["studio"])
        .lease(lease(&typ)?);
    let cx = approved(&evidence);
    let request = CreateServer::request("studio", PROJECT, "M2-M")?;
    for local in [true, false] {
        let client = cx.client::<CreateServer>(&[]);
        let prepared = client.prepare(&request, cx.intent)?;
        let mut storage = PlanStorage::new();
        let mut reviewed = ok(prepared.review(decision(CreateServer::RISK), &mut storage));
        let mut run = ok(reviewed.authorize(CLOCK()));
        let mut body = [1; 1024];
        let mut headers = [1; 512];
        if local {
            drop(run.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        } else {
            drop(run.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        }
        assert_eq!(
            run.delivery(),
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        ok(run.reconcile(Resolution::Partial));
        assert_eq!(run.delivery(), Delivery::Reconciled(Resolution::Partial));
        assert!(
            run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
        assert!(client.transport.is_complete());
    }
    Ok(())
}

#[test]
fn price_overflow_and_unknown_capacity_are_not_approvals() -> Result<()> {
    let typ = offer()?;
    let day = Duration::new(86400, 0)?;
    let quote = |duration, bps, count, price| {
        AppleLease::new(&typ, AppleCommitment::Day, duration, bps, count, price)
    };
    assert_eq!(
        quote(Duration::new(86399, 999_999_999)?, BPS, 1, price(100, 0)).err(),
        Some(Limit)
    );
    for n in [0, 101] {
        assert_eq!(quote(day, BPS, n, price(100, 0)).err(), Some(Limit));
    }
    assert_eq!(quote(day, BPS, 1, price(0, 0)).err(), Some(Invalid));
    assert_eq!(quote(day, BPS, 2, price(100, 0)).err(), Some(Limit));
    assert_eq!(quote(day, BPS, 2, price(u128::MAX, 0)).err(), Some(Limit));
    assert_eq!(quote(day, BPS, 1, price(u128::MAX, 1)).err(), Some(Limit));
    assert_eq!(
        quote(day, 2_000_000_000, 1, price(100, 0)).err(),
        Some(Denied)
    );
    assert_eq!(
        quote(day, 3_000_000_000, 1, price(80, 20)).err(),
        Some(Combination)
    );
    assert_eq!(quote(day, 0, 1, price(100, 0)).err(), Some(Invalid));
    for stock in ["no_stock", "unknown_stock"] {
        let typ = case().exchange(
            GetServerType::request("M2-M")?,
            Method::Get,
            &format!("{BASE}/server-type/M2-M"),
            None,
            &offer_json().replace("low_stock", stock),
        );
        let order = review::<CreateServer>(&[])
            .names(&["studio"])
            .lease(lease(&typ)?);
        approved(&order).rejects(&CreateServer::request("studio", PROJECT, "M2-M")?, Denied);
    }
    Ok(())
}

#[test]
fn same_sku_does_not_authorize_another_order_image_or_quantity() -> Result<()> {
    use BatchCreateServersRequestBatchInnerCreateServerRequest as Machine;
    let typ = offer()?;
    let request = || CreateServer::request("studio", PROJECT, "M2-M");
    let order = review::<CreateServer>(&[])
        .names(&["studio"])
        .lease(lease(&typ)?);
    let cx = approved(&order);
    cx.rejects(&CreateServer::request("studio", OTHER, "M2-M")?, Scope);
    cx.rejects(&CreateServer::request("studio", PROJECT, "M1-M")?, Scope);
    cx.rejects(&CreateServer::request("other", PROJECT, "M2-M")?, Denied);
    cx.rejects(
        &request()?.with(CreateServer::COMMITMENT_TYPE, "renewed_monthly")?,
        Denied,
    );
    cx.rejects(
        &request()?.with(CreateServer::PUBLIC_BANDWIDTH_BPS, 2_000_000_000)?,
        Denied,
    );
    cx.rejects(&request()?.with(CreateServer::ENABLE_VPC, true)?, Denied);
    cx.rejects(&request()?.with(CreateServer::ENABLE_KEXT, true)?, Denied);
    cx.rejects(&request()?.with_null(CreateServer::OS_ID)?, Invalid);
    cx.rejects(&request()?.with(CreateServer::OS_ID, OS_ID)?, Denied);
    let image = case().exchange(
        GetOS::request(OS_ID)?,
        Method::Get,
        &format!("{BASE}/os/{OS_ID}"),
        None,
        &os().replace("M2-M", "M1-M"),
    );
    let image_order = order.image(&image);
    approved(&image_order).rejects(&request()?.with(CreateServer::OS_ID, OS_ID)?, Combination);
    approved(&image_order).rejects(&request()?.with(CreateServer::OS_ID, OTHER)?, Scope);
    approved(&image_order).rejects(&request()?, Denied);

    let one = Machine::object()?.with(Machine::NAME, "studio")?;
    let two = Machine::object()?.with(Machine::NAME, "other")?;
    let evidence = review::<BatchCreateServers>(&[])
        .names(&["studio", "other"])
        .lease(lease(&typ)?);
    let cx = approved(&evidence);
    cx.rejects(
        &BatchCreateServers::request(PROJECT, "M2-M", &[&one, &two])?,
        Denied,
    );
    cx.rejects(
        &BatchCreateServers::request(PROJECT, "M2-M", &[&two, &one])?,
        Denied,
    );
    cx.rejects(&BatchCreateServers::request(PROJECT, "M2-M", &[])?, Limit);
    cx.rejects(
        &BatchCreateServers::request(PROJECT, "M2-M", &[&one; 101])?,
        Limit,
    );
    cx.rejects(
        &BatchCreateServers::request(PROJECT, "M2-M", &[&Machine::object()?])?,
        Missing,
    );
    approved(&evidence.names(&["studio", "studio"])).rejects(
        &BatchCreateServers::request(PROJECT, "M2-M", &[&one, &one])?,
        Duplicate,
    );
    Ok(())
}

#[test]
fn independent_review_cannot_transfer_to_a_new_server_zone_or_action() -> Result<()> {
    let current = read_server(&server())?;
    let request = RebootServer::request(ID)?;
    for wrong in [
        AppleReview::default(),
        review::<DeleteServer>(&[ID]),
        review::<RebootServer>(&[]),
        review::<RebootServer>(&[ID, OTHER]),
        review::<RebootServer>(&[OTHER]),
        AppleReview::for_operation::<RebootServer>(org(), Zone::FrPar3, &[ID]),
        AppleReview::for_operation::<RebootServer>(project(), Zone::FrPar1, &[ID]),
    ] {
        approved(&wrong.server(&current).effects(&[Reboot])).rejects(&request, Denied);
    }
    let right = review::<RebootServer>(&[ID])
        .server(&current)
        .effects(&[Reboot]);
    Case {
        intent: Intent::default()
            .sensitive()
            .apple(&right)
            .accept_contract(),
        ..case()
    }
    .rejects(&request, Denied);
    Case {
        intent: Intent::default()
            .sensitive()
            .apple(&right)
            .apple(&AppleReview::default()),
        ..case()
    }
    .rejects(&request, Denied);
    approved(&right.effects(&[])).rejects(&request, Denied);
    approved(
        &review::<RebootServer>(&[OTHER])
            .server(&current)
            .effects(&[Reboot]),
    )
    .rejects(&RebootServer::request(OTHER)?, Scope);
    approved(&review::<StartConnectivityDiagnostic>(&[]).server(&current))
        .rejects(&StartConnectivityDiagnostic::request(OTHER)?, Scope);
    for unavailable in [
        server().replace("ready", "reinstalling"),
        server().replace("ready", "error"),
        server().replace(r#""delivered":true"#, r#""delivered":false"#),
        server().replace(
            r#""deletion_scheduled":false"#,
            r#""deletion_scheduled":true"#,
        ),
    ] {
        let state = read_server(&unavailable)?;
        approved(&right.server(&state)).rejects(&request, Denied);
    }
    Ok(())
}

#[test]
fn no_release_before_all_time_limits_and_renewal_cancellation() -> Result<()> {
    let typ = offer()?;
    let current = read_server(&server())?;
    let request = DeleteServer::request(ID)?;
    let base = review::<DeleteServer>(&[ID])
        .server(&current)
        .offer(&typ)
        .effects(&[Release]);
    approved(&base).rejects(&request, Denied);
    for now in [
        "2026-03-01T03:04:05.1Z",
        NOW,
        "2026-03-02T03:04:05.009999999Z",
    ] {
        approved(&base.observed_at(Timestamp::parse(now)?)).rejects(&request, Denied);
    }
    let release = base.observed_at(Timestamp::parse(END)?);
    approved(&release.effects(&[])).rejects(&request, Denied);
    for locked in [
        server().replace("duration_24h", "renewed_monthly"),
        server().replace(END, "2026-03-03T03:04:05Z"),
    ] {
        let state = read_server(&locked)?;
        approved(&release.server(&state)).rejects(&request, Denied);
    }
    let longer = case().exchange(
        GetServerType::request("M2-M")?,
        Method::Get,
        &format!("{BASE}/server-type/M2-M"),
        None,
        &offer_json().replace("86400s", "86400.000000001s"),
    );
    approved(&release.offer(&longer)).rejects(&request, Denied);
    assert_eq!(lease(&longer).err(), Some(Limit));
    Ok(())
}

#[test]
fn reinstall_requires_disk_reset_beta_and_extension_authorization_separately() -> Result<()> {
    let typ = offer()?;
    let current = read_server(&server())?;
    let beta = os().replace("false", "true");
    let image = case().exchange(
        GetOS::request(OS_ID)?,
        Method::Get,
        &format!("{BASE}/os/{OS_ID}"),
        None,
        &beta,
    );
    let request = ReinstallServer::request(ID)?
        .with(ReinstallServer::OS_ID, OS_ID)?
        .with(ReinstallServer::ENABLE_KEXT, true)?;
    let base = review::<ReinstallServer>(&[ID])
        .server(&current)
        .offer(&typ);
    let all = base.effects(&[Erase, BetaImage, KernelExtensions]);
    approved(&all).rejects(&request, Denied);
    for effects in [
        &[BetaImage, KernelExtensions],
        &[Erase, KernelExtensions],
        &[Erase, BetaImage],
    ] {
        approved(&base.image(&image).effects(effects)).rejects(&request, Denied);
    }
    approved(&all).rejects(
        &ReinstallServer::request(ID)?.with_null(ReinstallServer::OS_ID)?,
        Invalid,
    );
    let _ = approved(&base.effects(&[Erase])).exchange(
        ReinstallServer::request(ID)?,
        Method::Post,
        &format!("{BASE}/servers/{ID}/reinstall"),
        Some("{}"),
        &server(),
    );
    Ok(())
}

#[test]
fn scheduling_network_and_rename_are_not_empty_or_unpriced_patches() -> Result<()> {
    let typ = offer()?;
    let current = read_server(&server())?;
    let request = || UpdateServer::request(ID);
    let base = review::<UpdateServer>(&[ID])
        .server(&current)
        .observed_at(Timestamp::parse(NOW)?);
    approved(&base).rejects(&request()?.with(UpdateServer::NAME, "next")?, Denied);
    let evidence = base.lease(lease(&typ)?);
    let cx = approved(&evidence);
    cx.rejects(&request()?, Missing);
    cx.rejects(
        &request()?.with_null(UpdateServer::PUBLIC_BANDWIDTH_BPS)?,
        Invalid,
    );
    cx.rejects(&request()?.with(UpdateServer::ENABLE_VPC, true)?, Denied);
    cx.rejects(
        &request()?.with(UpdateServer::SCHEDULE_DELETION, false)?,
        Combination,
    );
    let schedule = request()?.with(UpdateServer::SCHEDULE_DELETION, true)?;
    cx.rejects(&schedule, Denied);
    let cancel =
        CommitmentTypeValue::object()?.with(CommitmentTypeValue::COMMITMENT_TYPE, "none")?;
    cx.rejects(
        &request()?.with(UpdateServer::COMMITMENT_TYPE, &cancel)?,
        Combination,
    );
    let scheduled = evidence.effects(&[ScheduleDeletion]);
    approved(&scheduled.observed_at(Timestamp::parse(END)?)).rejects(&schedule, Combination);
    let reply = server().replace(
        r#""deletion_scheduled":false"#,
        r#""deletion_scheduled":true"#,
    );
    let _ = approved(&scheduled).exchange(
        schedule,
        Method::Patch,
        &format!("{BASE}/servers/{ID}"),
        Some(r#"{"schedule_deletion":true}"#),
        &reply,
    );
    let pending = read_server(&reply)?;
    let cancel = scheduled.server(&pending).effects(&[CancelDeletion]);
    let _ = approved(&cancel).exchange(
        request()?.with(UpdateServer::SCHEDULE_DELETION, false)?,
        Method::Patch,
        &format!("{BASE}/servers/{ID}"),
        Some(r#"{"schedule_deletion":false}"#),
        &server(),
    );
    Ok(())
}

#[test]
fn incomplete_billing_history_cannot_authorize_irreversible_actions() -> Result<()> {
    let typ = offer()?;
    for missing in [
        server().replace(r#""commitment":"#, r#""unrecognized":"#),
        server().replace("public_bandwidth_bps", "other_bandwidth"),
        server().replace("deletable_at", "unknown_time"),
        server().replace("created_at", "unknown_time"),
    ] {
        let old = read_server(&missing)?;
        let reboot = review::<RebootServer>(&[ID])
            .server(&old)
            .effects(&[Reboot]);
        approved(&reboot).rejects(&RebootServer::request(ID)?, Missing);
        let erase = review::<ReinstallServer>(&[ID])
            .server(&old)
            .offer(&typ)
            .effects(&[Erase]);
        approved(&erase).rejects(&ReinstallServer::request(ID)?, Missing);
    }
    let old = read_server(&server().replace(END, "2026-03-04T00:00:00Z"))?;
    let patch = review::<UpdateServer>(&[ID])
        .server(&old)
        .lease(lease(&typ)?)
        .observed_at(Timestamp::parse(NOW)?);
    approved(&patch).rejects(
        &UpdateServer::request(ID)?.with(UpdateServer::NAME, "next")?,
        Limit,
    );
    let renewing = read_server(&server().replace("duration_24h", "renewed_monthly"))?;
    let term = CommitmentTypeValue::object()?
        .with(CommitmentTypeValue::COMMITMENT_TYPE, "duration_24h")?;
    approved(&patch.server(&renewing)).rejects(
        &UpdateServer::request(ID)?.with(UpdateServer::COMMITMENT_TYPE, &term)?,
        Combination,
    );
    Ok(())
}
