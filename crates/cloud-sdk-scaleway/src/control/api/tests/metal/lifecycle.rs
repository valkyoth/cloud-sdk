use super::*;

fn change<'a, O: Operation>(action: Change<'a>) -> MetalReview<'a> {
    review::<O>(&[SERVER]).state(READY).change(action)
}

#[test]
fn start_stop_reboot_and_delete_have_different_effects() -> Result<()> {
    let path = format!("{BM}/servers/{SERVER}");
    let stopped = MetalState {
        power: MetalPower::Stopped,
        ..READY
    };
    let start = change::<bm::StartServer>(Change::Boot(MetalBoot::Normal)).state(stopped);
    let response = cx(&start).exchange(
        bm::StartServer::request(SERVER)?.with(bm::StartServer::BOOT_TYPE, "normal")?,
        Method::Post,
        &format!("{path}/start"),
        Some(r#"{"boot_type":"normal"}"#),
        &server("starting", ""),
    );
    assert_eq!(
        response.data()?.metal_state(MetalGoal::Ready)?,
        TaskState::Known(State::Running)
    );
    let _ = cx(&change::<bm::StartServer>(Change::Boot(MetalBoot::Default)).state(stopped))
        .exchange(
            bm::StartServer::request(SERVER)?,
            Method::Post,
            &format!("{path}/start"),
            Some("{}"),
            &server("starting", ""),
        );
    let stop = change::<bm::StopServer>(Change::Stop);
    let response = cx(&stop).exchange(
        bm::StopServer::request(SERVER)?,
        Method::Post,
        &format!("{path}/stop"),
        Some("{}"),
        &server("stopped", ""),
    );
    assert_eq!(
        response.data()?.metal_state(MetalGoal::Stopped)?,
        TaskState::Known(State::Succeeded)
    );
    let reboot = change::<bm::RebootServer>(Change::Boot(MetalBoot::Rescue(&[KEY])));
    let request = bm::RebootServer::request(SERVER)?
        .with(bm::RebootServer::BOOT_TYPE, "rescue")?
        .with(bm::RebootServer::SSH_KEY_IDS, &[KEY])?;
    let result = cx(&reboot).exchange(
        request,
        Method::Post,
        &format!("{path}/reboot"),
        Some(&format!(
            r#"{{"boot_type":"rescue","ssh_key_ids":["{KEY}"]}}"#
        )),
        &server(
            "ready",
            r#","boot_type":"rescue","rescue_server":{"user":"example","password":"synthetic"}"#,
        ),
    );
    assert!(
        result
            .data()?
            .with_rescue_login(|user, pass| user == "example" && pass == "synthetic")?
    );
    let deleted = cx(&change::<bm::DeleteServer>(Change::Delete)).exchange(
        bm::DeleteServer::request(SERVER)?,
        Method::Delete,
        &path,
        None,
        &server("deleting", ""),
    );
    assert_eq!(
        deleted.data()?.with_rescue_login(|_, _| ()).err(),
        Some(Missing)
    );
    Ok(())
}

#[test]
fn server_changes_and_options_keep_null_and_expiration() -> Result<()> {
    let path = format!("{BM}/servers/{SERVER}");
    let change_set = Change::Update {
        protection: Some(false),
        cancel_deletion: true,
        user_data: true,
    };
    let review = change::<bm::UpdateServer>(change_set).state(MetalState {
        protected: true,
        scheduled_deletion: true,
        ..READY
    });
    let update = bm::UpdateServer::request(SERVER)?
        .with(bm::UpdateServer::NAME, "node")?
        .with_null(bm::UpdateServer::DESCRIPTION)?
        .with(bm::UpdateServer::TAGS, &["ops"])?
        .with(bm::UpdateServer::PROTECTED, false)?
        .with(bm::UpdateServer::USER_DATA, b"data")?
        .with(bm::UpdateServer::SCHEDULED_DELETION, false)?;
    let _=cx(&review).exchange(update,Method::Patch,&path,
        Some(r#"{"name":"node","description":null,"tags":["ops"],"protected":false,"user_data":"ZGF0YQ==","scheduled_deletion":false}"#),
        &server("ready",r#","protected":false,"scheduled_deletion":false"#));
    let expires = "2026-03-02T00:01:00Z";
    let add = super::review::<bm::AddOptionServer>(&[SERVER, OPTION])
        .state(READY)
        .change(Change::AddOption {
            now: Timestamp::parse("2026-03-02T00:00:00Z")?,
            expires_at: Some(Timestamp::parse(expires)?),
        });
    let option = format!("{path}/options/{OPTION}");
    let _ = cx(&add).exchange(
        bm::AddOptionServer::request(SERVER, OPTION)?
            .with(bm::AddOptionServer::EXPIRES_AT, expires)?,
        Method::Post,
        &option,
        Some(r#"{"expires_at":"2026-03-02T00:01:00Z"}"#),
        &server("ready", ""),
    );
    let remove = super::review::<bm::DeleteOptionServer>(&[SERVER, OPTION])
        .state(READY)
        .change(Change::RemoveOption);
    let _ = cx(&remove).exchange(
        bm::DeleteOptionServer::request(SERVER, OPTION)?,
        Method::Delete,
        &option,
        None,
        &server("ready", ""),
    );
    Ok(())
}

#[test]
fn commitments_and_monthly_migration_are_distinct_paid_actions() -> Result<()> {
    let path = format!("{BM}/servers/{SERVER}");
    let _ = cx(&change::<bm::MigrateServerToMonthlyOffer>(
        Change::MigrateMonthly,
    ))
    .exchange(
        bm::MigrateServerToMonthlyOffer::request(SERVER)?,
        Method::Post,
        &format!("{path}/migrate-offer-monthly"),
        None,
        &server("migrating", ""),
    );
    let _ = cx(&change::<bm::UpdateServerCommitment>(Change::AutoRenew(
        false,
    )))
    .exchange(
        bm::UpdateServerCommitment::request(SERVER, false)?,
        Method::Post,
        &format!("{path}/update-commitment"),
        Some(r#"{"auto_renewal":false}"#),
        &server("ready", r#","commitment":{"auto_renewal":false}"#),
    );
    let _ = cx(&change::<bm::UpgradeServerCommitment>(Change::Commit(
        "one_year",
    )))
    .exchange(
        bm::UpgradeServerCommitment::request(SERVER, "one_year")?,
        Method::Post,
        &format!("{path}/upgrade-commitment"),
        Some(r#"{"period":"one_year"}"#),
        &server(
            "ready",
            r#","commitment":{"period":"one_year","discount_rate_percent":20}"#,
        ),
    );
    Ok(())
}

#[test]
fn remote_console_is_independently_reviewed_scoped_and_expiring() -> Result<()> {
    let now = Timestamp::parse("2026-03-02T01:00:00Z")?;
    let installed = Timestamp::parse("2026-03-02T00:00:00Z")?;
    let expires = Timestamp::parse("2026-03-02T02:00:00Z")?;
    let permit = |time, option_active| {
        change::<bm::StartBMCAccess>(Change::OpenConsole {
            source: core::net::Ipv4Addr::new(192, 0, 2, 1),
            installed,
            now: time,
            option_active,
        })
    };
    let path = format!("{BM}/servers/{SERVER}/bmc-access");
    let url = "https://console.example.invalid/session";
    let item = format!(
        r#"{{"server_id":"{SERVER}","zone":"fr-par-1","url":"{url}","login":"example","password":"synthetic","expires_at":"2026-03-02T02:00:00Z","srn":"srn://elastic-metal.scw.eu/zones/fr-par-1/servers/{SERVER}/bmc-access"}}"#
    );
    let request = bm::StartBMCAccess::request(SERVER, "192.0.2.1")?;
    cx(&permit(installed, true)).rejects(&request, Denied);
    cx(&permit(now, false)).rejects(&request, Denied);
    cx(&permit(now, true)).rejects(&bm::StartBMCAccess::request(SERVER, "192.0.2.2")?, Denied);
    cx(&permit(now, true)).rejects(&bm::StartBMCAccess::request(SERVER, "::1")?, Value);
    let result = cx(&permit(now, true)).exchange(
        request,
        Method::Post,
        &path,
        Some(r#"{"ip":"192.0.2.1"}"#),
        &item,
    );
    let data = result.data()?;
    assert!(
        data.with_active_console(url, now, |user, key| user == "example"
            && key == "synthetic")?
    );
    assert_eq!(
        format!("{:?}", data.get(bm::BMCAccess::PASSWORD)?.required()?),
        "Observed([redacted])"
    );
    let get = review::<bm::GetBMCAccess>(&[SERVER]);
    let result = cx(&get).exchange(
        bm::GetBMCAccess::request(SERVER)?,
        Method::Get,
        &path,
        None,
        &item,
    );
    let data = result.data()?;
    assert_eq!(
        data.with_active_console(url, expires, |_, _| ()).err(),
        Some(Denied)
    );
    assert_eq!(
        data.with_active_console("https://else.invalid/", now, |_, _| ())
            .err(),
        Some(Scope)
    );
    bad(
        cx(&get),
        bm::GetBMCAccess::request(SERVER)?,
        &item.replace(SERVER, OTHER),
        Scope,
    );
    bad(
        cx(&get),
        bm::GetBMCAccess::request(SERVER)?,
        &item.replace(url, "http://not-trusted.invalid/"),
        Value,
    );
    bad(
        cx(&get),
        bm::GetBMCAccess::request(SERVER)?,
        &item.replace("expires_at", "expiry"),
        Value,
    );
    let _ = cx(&change::<bm::StopBMCAccess>(Change::CloseConsole)).exchange(
        bm::StopBMCAccess::request(SERVER)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn unknown_or_protected_state_never_enables_a_change() -> Result<()> {
    let request = bm::DeleteServer::request(SERVER)?;
    cx(&review::<bm::DeleteServer>(&[SERVER]).change(Change::Delete)).rejects(&request, Denied);
    for state in [
        MetalState {
            protected: true,
            ..READY
        },
        MetalState {
            scheduled_deletion: true,
            ..READY
        },
    ] {
        cx(&change::<bm::DeleteServer>(Change::Delete).state(state)).rejects(&request, Denied);
    }
    cx(&change::<bm::StartServer>(Change::Boot(MetalBoot::Normal)))
        .rejects(&bm::StartServer::request(SERVER)?, Denied);
    let review = change::<bm::RebootServer>(Change::Boot(MetalBoot::Rescue(&[KEY])));
    cx(&review).rejects(
        &bm::RebootServer::request(SERVER)?
            .with(bm::RebootServer::BOOT_TYPE, "rescue")?
            .with(bm::RebootServer::SSH_KEY_IDS, &[OTHER])?,
        Denied,
    );
    let patch = change::<bm::UpdateServer>(Change::Update {
        protection: None,
        cancel_deletion: false,
        user_data: false,
    });
    cx(&patch).rejects(
        &bm::UpdateServer::request(SERVER)?.with_null(bm::UpdateServer::DESCRIPTION)?,
        Missing,
    );
    cx(&patch).rejects(
        &bm::UpdateServer::request(SERVER)?.with(bm::UpdateServer::SCHEDULED_DELETION, true)?,
        Value,
    );
    cx(&patch).rejects(
        &bm::UpdateServer::request(SERVER)?.with(bm::UpdateServer::PROTECTED, false)?,
        Denied,
    );
    cx(&patch).rejects(
        &bm::UpdateServer::request(SERVER)?
            .with(bm::UpdateServer::DESCRIPTION, &"x".repeat(256))?,
        Limit,
    );
    cx(&change::<bm::UpdateServerCommitment>(Change::AutoRenew(
        false,
    )))
    .rejects(&bm::UpdateServerCommitment::request(SERVER, true)?, Denied);
    cx(&change::<bm::UpgradeServerCommitment>(Change::Commit(
        "one_month",
    )))
    .rejects(
        &bm::UpgradeServerCommitment::request(SERVER, "one_year")?,
        Denied,
    );
    Ok(())
}
