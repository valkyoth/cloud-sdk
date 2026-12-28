use super::*;
use BatchCreateServersRequestBatchInnerCreateServerRequest as Machine;

#[test]
fn individual_and_atomic_orders_bind_names_counts_defaults_and_price() -> Result<()> {
    let typ = offer()?;
    let order = review::<CreateServer>(&[])
        .names(&["studio"])
        .lease(lease(&typ)?);
    let response = approved(&order).exchange(
        CreateServer::request("studio", PROJECT, "M2-M")?,
        Method::Post,
        &format!("{BASE}/servers"),
        Some(&format!(
            r#"{{"name":"studio","project_id":"{PROJECT}","type":"M2-M"}}"#
        )),
        &server(),
    );
    assert!(
        response
            .data()?
            .get(Server::ID)?
            .required()?
            .inspect(|s| s == ID)?
    );

    let one = Machine::object()?.with(Machine::NAME, "studio")?;
    let two = Machine::object()?.with(Machine::NAME, "other")?;
    let machines = [&one, &two];
    let batch = BatchCreateServers::request(PROJECT, "M2-M", &machines)?
        .with(BatchCreateServers::COMMITMENT_TYPE, "duration_24h")?;
    let lease = AppleLease::new(
        &typ,
        AppleCommitment::Day,
        Duration::new(86400, 0)?,
        BPS,
        2,
        price(50, 0),
    )?;
    let evidence = review::<BatchCreateServers>(&[])
        .names(&["studio", "other"])
        .lease(lease);
    let body = format!(
        concat!(
            r#"{{"project_id":"{}","type":"M2-M","commitment_type":"duration_24h","#,
            r#""requests":[{{"name":"studio"}},{{"name":"other"}}]}}"#
        ),
        PROJECT
    );
    let other = server().replace(ID, OTHER).replace("studio", "other");
    let _ = approved(&evidence).exchange(
        batch,
        Method::Post,
        &format!("{BASE}/batch-create-servers"),
        Some(&body),
        &format!(r#"{{"servers":[{other},{}]}}"#, server()),
    );
    Ok(())
}

#[test]
fn nested_monthly_commitment_bandwidth_and_explicit_nonrenewal() -> Result<()> {
    let typ = offer()?;
    let current = read_server(&server())?;
    let monthly = AppleLease::new(
        &typ,
        AppleCommitment::RenewedMonthly,
        Duration::new(2_678_400, 0)?,
        2_000_000_000,
        1,
        price(80, 20),
    )?;
    let base = review::<UpdateServer>(&[ID]).observed_at(Timestamp::parse(NOW)?);
    let evidence = base.server(&current).lease(monthly);
    let term = CommitmentTypeValue::object()?
        .with(CommitmentTypeValue::COMMITMENT_TYPE, "renewed_monthly")?;
    let change = UpdateServer::request(ID)?
        .with(UpdateServer::PUBLIC_BANDWIDTH_BPS, 2_000_000_000)?
        .with(UpdateServer::COMMITMENT_TYPE, &term)?;
    let result = server()
        .replace("duration_24h", "renewed_monthly")
        .replace("1000000000", "2000000000");
    let _=approved(&evidence).exchange(change,Method::Patch,&format!("{BASE}/servers/{ID}"),
        Some(r#"{"commitment_type":{"commitment_type":"renewed_monthly"},"public_bandwidth_bps":2000000000}"#),&result);
    let renewed = read_server(&result)?;
    let cancel = AppleLease::new(
        &typ,
        AppleCommitment::NoRenewal,
        Duration::new(2_678_400, 0)?,
        2_000_000_000,
        1,
        price(80, 20),
    )?;
    let evidence = base.server(&renewed).lease(cancel);
    let term = CommitmentTypeValue::object()?.with(CommitmentTypeValue::COMMITMENT_TYPE, "none")?;
    let _ = approved(&evidence).exchange(
        UpdateServer::request(ID)?.with(UpdateServer::COMMITMENT_TYPE, &term)?,
        Method::Patch,
        &format!("{BASE}/servers/{ID}"),
        Some(r#"{"commitment_type":{"commitment_type":"none"}}"#),
        &result.replace(r#""cancelled":false"#, r#""cancelled":true"#),
    );
    Ok(())
}

#[test]
fn separate_restart_reinstall_and_release_authority() -> Result<()> {
    let typ = offer()?;
    let current = read_server(&server())?;
    let reboot = review::<RebootServer>(&[ID])
        .server(&current)
        .effects(&[Reboot]);
    let _ = approved(&reboot).exchange(
        RebootServer::request(ID)?,
        Method::Post,
        &format!("{BASE}/servers/{ID}/reboot"),
        Some("{}"),
        &server().replace("ready", "rebooting"),
    );

    let beta = os().replace(OS_ID, OTHER).replace("false", "true");
    let image = case().exchange(
        GetOS::request(OTHER)?,
        Method::Get,
        &format!("{BASE}/os/{OTHER}"),
        None,
        &beta,
    );
    let reinstall = review::<ReinstallServer>(&[ID])
        .server(&current)
        .offer(&typ)
        .image(&image)
        .effects(&[Erase, BetaImage, KernelExtensions]);
    let installed = server()
        .replace(&os(), &beta)
        .replace("ready", "reinstalling")
        .replace(r#""kext_enabled":false"#, r#""kext_enabled":true"#);
    let _ = approved(&reinstall).exchange(
        ReinstallServer::request(ID)?
            .with(ReinstallServer::OS_ID, OTHER)?
            .with(ReinstallServer::ENABLE_KEXT, true)?,
        Method::Post,
        &format!("{BASE}/servers/{ID}/reinstall"),
        Some(&format!(r#"{{"os_id":"{OTHER}","enable_kext":true}}"#)),
        &installed,
    );
    let release = review::<DeleteServer>(&[ID])
        .server(&current)
        .offer(&typ)
        .observed_at(Timestamp::parse(END)?)
        .effects(&[Release]);
    let _ = approved(&release).exchange(
        DeleteServer::request(ID)?,
        Method::Delete,
        &format!("{BASE}/servers/{ID}"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn diagnostic_returns_information_not_action_authority() -> Result<()> {
    let current = read_server(&server())?;
    let check = review::<StartConnectivityDiagnostic>(&[]).server(&current);
    let _ = approved(&check).exchange(
        StartConnectivityDiagnostic::request(ID)?,
        Method::Post,
        &format!("{BASE}/connectivity-diagnostics"),
        Some(&format!(r#"{{"server_id":"{ID}"}}"#)),
        &format!(r#"{{"diagnostic_id":"{OTHER}"}}"#),
    );
    let state = format!(
        concat!(
            r#"{{"id":"{}","zone":"fr-par-3","status":"completed","#,
            r#""is_healthy":false,"supported_actions":["reboot_server","reinstall_server"]}}"#
        ),
        OTHER
    );
    let _ = case().exchange(
        GetConnectivityDiagnostic::request(OTHER)?,
        Method::Get,
        &format!("{BASE}/connectivity-diagnostics/{OTHER}"),
        None,
        &state,
    );
    approved(&check).rejects(&RebootServer::request(ID)?, ContractError::Intent);
    Ok(())
}

#[test]
fn patch_accepts_transient_network_status_but_not_unrequested_changes() -> Result<()> {
    let typ = offer()?;
    let old = read_server(&server())?;
    let evidence = review::<UpdateServer>(&[ID])
        .server(&old)
        .lease(lease(&typ)?)
        .observed_at(Timestamp::parse(NOW)?)
        .effects(&[EnableVpc]);
    let change = UpdateServer::request(ID)?
        .with(UpdateServer::NAME, "next")?
        .with(UpdateServer::ENABLE_VPC, true)?;
    let path = format!("{BASE}/servers/{ID}");
    let body = r#"{"name":"next","enable_vpc":true}"#;
    let pending = server()
        .replace("studio", "next")
        .replace("vpc_disabled", "vpc_updating");
    for invalid in [
        pending.replace("next", "unrequested"),
        pending.replace("vpc_updating", "vpc_disabled"),
        pending.replace("03:05:10Z", "03:04:59Z"),
        pending.replace(
            r#""deletion_scheduled":false"#,
            r#""deletion_scheduled":true"#,
        ),
    ] {
        invalid::bad_change(
            approved(&evidence),
            &change,
            Method::Patch,
            &path,
            body,
            &invalid,
        )?;
    }
    let _ = approved(&evidence).exchange(change, Method::Patch, &path, Some(body), &pending);

    let active = read_server(&server().replace("vpc_disabled", "vpc_enabled"))?;
    let disable = evidence.server(&active).effects(&[DisableVpc]);
    let _ = approved(&disable).exchange(
        UpdateServer::request(ID)?.with(UpdateServer::ENABLE_VPC, false)?,
        Method::Patch,
        &path,
        Some(r#"{"enable_vpc":false}"#),
        &server(),
    );
    Ok(())
}

#[test]
fn do_not_schedule_automatic_release_of_a_renewing_machine() -> Result<()> {
    let typ = offer()?;
    let current = read_server(&server().replace("duration_24h", "renewed_monthly"))?;
    let price = AppleLease::new(
        &typ,
        AppleCommitment::RenewedMonthly,
        Duration::new(2_678_400, 0)?,
        BPS,
        1,
        price(100, 0),
    )?;
    let evidence = review::<UpdateServer>(&[ID])
        .observed_at(Timestamp::parse(NOW)?)
        .server(&current)
        .lease(price)
        .effects(&[ScheduleDeletion]);
    approved(&evidence).rejects(
        &UpdateServer::request(ID)?.with(UpdateServer::SCHEDULE_DELETION, true)?,
        ContractError::Combination,
    );
    Ok(())
}
