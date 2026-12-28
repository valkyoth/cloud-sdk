use super::*;

#[test]
fn offer_option_and_os_lists_and_details() -> Result<()> {
    let offer = format!(
        r#"{{"id":"{OFFER}","name":"EM-1","zone":"fr-par-1","stock":"available","enable":true,"disks":[{{"capacity":"9007199254740993"}}],"subscription_period":"hourly","price_per_hour":{{"currency_code":"EUR","units":2,"nanos":123}},"srn":"srn://elastic-metal.scw.eu/zones/fr-par-1/offers/{OFFER}"}}"#
    );
    let list = bm::ListOffers::request()?
        .with(bm::ListOffers::NAME, "EM")?
        .with(bm::ListOffers::SUBSCRIPTION_PERIOD, "hourly")?
        .with(bm::ListOffers::PAGE_SIZE, 10)?
        .with(bm::ListOffers::PAGE, 1)?;
    one(cx(&review::<bm::ListOffers>(&[])).exchange(
        list,
        Method::Get,
        &format!("{BM}/offers?page=1&page_size=10&subscription_period=hourly&name=EM"),
        None,
        &page("offers", &offer),
    ));
    let item = cx(&review::<bm::GetOffer>(&[OFFER])).exchange(
        bm::GetOffer::request(OFFER)?,
        Method::Get,
        &format!("{BM}/offers/{OFFER}"),
        None,
        &offer,
    );
    let disks = item.data()?.get(bm::Offer::DISKS)?.required()?;
    let disk = disks.iter().next().ok_or(Missing)??;
    assert_eq!(
        disk.get(bm::Disk::CAPACITY)?.required()?,
        9_007_199_254_740_993
    );
    let option = format!(
        r#"{{"id":"{OPTION}","name":"license","zone":"fr-par-1","type":"license","license":{{"os_id":"{OS}"}}}}"#
    );
    let list = bm::ListOptions::request()?
        .with(bm::ListOptions::OFFER_ID, OFFER)?
        .with(bm::ListOptions::PAGE, 1)?
        .with(bm::ListOptions::PAGE_SIZE, 20)?
        .with(bm::ListOptions::NAME, "license")?;
    one(cx(&review::<bm::ListOptions>(&[])).exchange(
        list,
        Method::Get,
        &format!("{BM}/options?page=1&page_size=20&offer_id={OFFER}&name=license"),
        None,
        &page("options", &option),
    ));
    let _ = cx(&review::<bm::GetOption>(&[OPTION])).exchange(
        bm::GetOption::request(OPTION)?,
        Method::Get,
        &format!("{BM}/options/{OPTION}"),
        None,
        &option,
    );
    let os = format!(
        r#"{{"id":"{OS}","name":"linux","zone":"fr-par-1","version":"1","enabled":true,"ssh":{{"required":true}},"custom_partitioning_supported":true}}"#
    );
    let list = bm::ListOS::request()?
        .with(bm::ListOS::PAGE, 1)?
        .with(bm::ListOS::PAGE_SIZE, 5)?
        .with(bm::ListOS::OFFER_ID, OFFER)?;
    one(cx(&review::<bm::ListOS>(&[])).exchange(
        list,
        Method::Get,
        &format!("{BM}/os?page=1&page_size=5&offer_id={OFFER}"),
        None,
        &page("os", &os),
    ));
    let _ = cx(&review::<bm::GetOS>(&[OS])).exchange(
        bm::GetOS::request(OS)?,
        Method::Get,
        &format!("{BM}/os/{OS}"),
        None,
        &os,
    );
    Ok(())
}

#[test]
fn servers_and_events_are_zone_and_project_scoped() -> Result<()> {
    let item = server(
        "ready",
        &format!(
            r#","tags":["prod","net"],"options":[{{"id":"{OPTION}"}}],"srn":"srn://elastic-metal.scw.eu/zones/fr-par-1/servers/{SERVER}""#
        ),
    );
    let list = bm::ListServers::request()?
        .with(bm::ListServers::PAGE, 1)?
        .with(bm::ListServers::PAGE_SIZE, 2)?
        .with(bm::ListServers::ORDER_BY, "created_at_desc")?
        .with(bm::ListServers::TAGS, &["prod", "net"])?
        .with(bm::ListServers::STATUS, &["ready", "stopped"])?
        .with(bm::ListServers::NAME, "node")?
        .with(bm::ListServers::PROJECT_ID, PROJECT)?
        .with(bm::ListServers::OPTION_ID, OPTION)?;
    one(cx(&review::<bm::ListServers>(&[])).exchange(list,Method::Get,
        &format!("{BM}/servers?page=1&page_size=2&order_by=created_at_desc&tags=prod&tags=net&status=ready&status=stopped&name=node&project_id={PROJECT}&option_id={OPTION}"),
        None,&page("servers",&item)));
    let result = cx(&review::<bm::GetServer>(&[SERVER])).exchange(
        bm::GetServer::request(SERVER)?,
        Method::Get,
        &format!("{BM}/servers/{SERVER}"),
        None,
        &item,
    );
    assert_eq!(
        result.data()?.metal_state(MetalGoal::Ready)?,
        TaskState::Known(State::Succeeded)
    );
    let event = format!(
        r#"{{"id":"{OTHER}","action":"start","created_at":"2026-03-02T00:00:00Z","updated_at":null}}"#
    );
    let list = bm::ListServerEvents::request(SERVER)?
        .with(bm::ListServerEvents::PAGE, 1)?
        .with(bm::ListServerEvents::PAGE_SIZE, 100)?
        .with(bm::ListServerEvents::ORDER_BY, "created_at_asc")?;
    one(cx(&review::<bm::ListServerEvents>(&[SERVER])).exchange(
        list,
        Method::Get,
        &format!("{BM}/servers/{SERVER}/events?page=1&page_size=100&order_by=created_at_asc"),
        None,
        &page("events", &event),
    ));
    Ok(())
}

#[test]
fn metrics_and_settings_keep_samples_and_false() -> Result<()> {
    let response = format!(
        r#"{{"pings":{{"points":[["2026-03-02T00:00:00Z",0.125],["2026-03-02T00:01:00Z",1]],"metadata":{{"server_id":"{SERVER}"}}}}}}"#
    );
    let result = cx(&review::<bm::GetServerMetrics>(&[SERVER])).exchange(
        bm::GetServerMetrics::request(SERVER)?,
        Method::Get,
        &format!("{BM}/servers/{SERVER}/metrics"),
        None,
        &response,
    );
    let series = result
        .data()?
        .get(bm::GetServerMetricsResponse::PINGS)?
        .required()?;
    let points = series.get(bm::TimeSeries::POINTS)?.required()?;
    assert!(
        points
            .iter()
            .next()
            .ok_or(Missing)??
            .sample()
            .inspect(|value| value == "0.125")?
    );

    let setting = format!(
        r#"{{"id":"{SETTING}","project_id":"{PROJECT}","zone":"fr-par-1","type":"smtp","enabled":false}}"#
    );
    let list = bm::ListSettings::request()?
        .with(bm::ListSettings::PAGE, 1)?
        .with(bm::ListSettings::PAGE_SIZE, 20)?
        .with(bm::ListSettings::ORDER_BY, "created_at_desc")?
        .with(bm::ListSettings::PROJECT_ID, PROJECT)?;
    one(cx(&review::<bm::ListSettings>(&[])).exchange(
        list,
        Method::Get,
        &format!("{BM}/settings?page=1&page_size=20&order_by=created_at_desc&project_id={PROJECT}"),
        None,
        &page("settings", &setting),
    ));
    let _ = cx(&review::<bm::UpdateSetting>(&[SETTING]).change(Change::Setting(false))).exchange(
        bm::UpdateSetting::request(SETTING, false)?,
        Method::Patch,
        &format!("{BM}/settings/{SETTING}"),
        Some(r#"{"enabled":false}"#),
        &setting,
    );
    Ok(())
}

#[test]
fn wrong_account_zone_parent_approval_and_page_evidence_fail() -> Result<()> {
    let selected = review::<bm::GetServer>(&[SERVER]);
    let valid = cx(&selected);
    let request = bm::GetServer::request(SERVER)?;
    Case {
        intent: Intent::default().metal(&selected),
        ..valid
    }
    .rejects(&request, Denied);
    Case {
        intent: valid.intent.accept_contract(),
        ..valid
    }
    .rejects(&request, Denied);
    cx(&review::<bm::DeleteServer>(&[SERVER])).rejects(&request, Denied);
    cx(&review::<bm::GetServer>(&[OTHER])).rejects(&request, Scope);
    cx(&review::<bm::GetServer>(&[SERVER, OTHER])).rejects(&request, Scope);
    cx(&MetalReview::for_operation::<bm::GetServer>(
        org(),
        Zone::FrPar1,
        &[SERVER],
    ))
    .rejects(&request, Scope);
    cx(&MetalReview::for_operation::<bm::GetServer>(
        project(),
        Zone::FrPar2,
        &[SERVER],
    ))
    .rejects(&request, Scope);
    let item = server("ready", "");
    for from in [PROJECT, ORG, SERVER, "fr-par-1"] {
        bad(
            valid,
            bm::GetServer::request(SERVER)?,
            &item.replace(from, OTHER),
            Scope,
        );
    }
    let list = review::<bm::ListServers>(&[]);
    let scoped = || bm::ListServers::request()?.with(bm::ListServers::PROJECT_ID, PROJECT);
    cx(&list).rejects(&bm::ListServers::request()?, Missing);
    cx(&list).rejects(&scoped()?.with(bm::ListServers::PAGE_SIZE, 101)?, Limit);
    cx(&list).rejects(
        &scoped()?.with(bm::ListServers::STATUS, &["future"])?,
        Value,
    );
    bad(
        cx(&list),
        scoped()?,
        &format!(r#"{{"servers":[{item},{item}],"total_count":2}}"#),
        Duplicate,
    );
    bad(cx(&list), scoped()?, r#"{"servers":[]}"#, Missing);
    bad(
        cx(&list),
        scoped()?.with(bm::ListServers::STATUS, &["stopped"])?,
        &page("servers", &item),
        Scope,
    );
    let metrics = review::<bm::GetServerMetrics>(&[SERVER]);
    for points in [
        r#"[["2026-01-01T00:00:00Z",1],["2026-01-01T00:00:00Z",2]]"#,
        r#"[["bad",1]]"#,
    ] {
        bad(
            cx(&metrics),
            bm::GetServerMetrics::request(SERVER)?,
            &format!(r#"{{"pings":{{"points":{points}}}}}"#),
            Value,
        );
    }
    Ok(())
}

#[test]
fn polling_does_not_confuse_a_stale_install_or_future_state_with_success() -> Result<()> {
    let goal = MetalGoal::Installed {
        os_id: OS,
        hostname: "node",
    };
    for (power, phase, expected) in [
        ("ready", "installing", TaskState::Known(State::Running)),
        ("ready", "unknown", TaskState::Unknown),
        ("future", "completed", TaskState::Unknown),
        ("ready", "error", TaskState::Known(State::Failed)),
        ("ready", "completed", TaskState::Known(State::Succeeded)),
        ("resetting", "completed", TaskState::Known(State::Running)),
    ] {
        let item = server(
            power,
            &format!(r#","install":{{"hostname":"node","os_id":"{OS}","status":"{phase}"}}"#),
        );
        let result = cx(&review::<bm::GetServer>(&[SERVER])).exchange(
            bm::GetServer::request(SERVER)?,
            Method::Get,
            &format!("{BM}/servers/{SERVER}"),
            None,
            &item,
        );
        assert_eq!(result.data()?.metal_state(goal)?, expected);
        if power == "ready" {
            assert_eq!(
                result.data()?.metal_state(MetalGoal::Installed {
                    os_id: OTHER,
                    hostname: "node"
                }),
                Err(Scope)
            );
        }
    }
    Ok(())
}
