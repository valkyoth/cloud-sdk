use super::*;

#[test]
fn no_cross_product_reuse_and_no_change_of_scope_or_operation() -> Result<()> {
    assert!(core::mem::size_of::<LbReview<'_>>() <= 128);
    let req = DeleteLb::request(LB, false)?;
    let choice = LbChange::DeleteKeepingIps;
    let exact = review(&req, choice);
    for evidence in [
        LbReview::default(),
        LbReview::new(project(), Zone::FrPar1, choice, &req),
        LbReview::new(org(), Zone::FrPar1, choice, &req).traffic_change(),
        LbReview::new(project(), Zone::FrPar2, choice, &req).traffic_change(),
        review(&req, LbChange::DeleteReleasingIps),
    ] {
        approved(evidence).rejects(&req, ContractError::Intent);
    }
    let cx = approved(exact);
    cx.rejects(&DeleteLb::request(IP, false)?, ContractError::Intent);
    cx.rejects(&DeleteLb::request(LB, true)?, ContractError::Intent);
    cx.rejects(&DeleteBackend::request(LB)?, ContractError::Intent);
    Case {
        intent: cx.intent.accept_contract(),
        ..cx
    }
    .rejects(&req, ContractError::Intent);
    let release = ReleaseIp::request(IP)?;
    let replaced = Case {
        intent: cx.intent.review_lb(review(&release, LbChange::ReleaseIp)),
        ..cx
    };
    replaced.rejects(&req, ContractError::Intent);
    let migration = MigrateLb::request(LB, "LB-M")?;
    let exact = review(&migration, LbChange::Resize);
    Case {
        intent: Intent::default().review_lb(exact),
        ..cx
    }
    .rejects(&migration, ContractError::Intent);
    approved(exact).rejects(&MigrateLb::request(LB, "LB-XL")?, ContractError::Intent);
    Ok(())
}

#[test]
fn bind_ordered_pools_nested_targets_and_explicit_nulls() -> Result<()> {
    let desired = SetBackendServers::request(BACK, &["192.0.2.1", "192.0.2.2"])?;
    let cx = approved(review(&desired, LbChange::Replace));
    cx.rejects(
        &SetBackendServers::request(BACK, &["192.0.2.2", "192.0.2.1"])?,
        ContractError::Intent,
    );
    cx.rejects(
        &SetBackendServers::request(BACK, &[])?,
        ContractError::Intent,
    );
    let email = SubscriberEmailConfigInput::object()?
        .with(SubscriberEmailConfigInput::EMAIL, "ops@example.test")?;
    let other = SubscriberEmailConfigInput::object()?
        .with(SubscriberEmailConfigInput::EMAIL, "other@example.test")?;
    let request =
        UpdateSubscriber::request(SUB, "alerts")?.with(UpdateSubscriber::EMAIL_CONFIG, &email)?;
    approved(review(&request, LbChange::Notify)).rejects(
        &UpdateSubscriber::request(SUB, "alerts")?.with(UpdateSubscriber::EMAIL_CONFIG, &other)?,
        ContractError::Intent,
    );
    let ip = UpdateIp::request(IP)?.with(UpdateIp::TAGS, &["blue"])?;
    approved(review(&ip, LbChange::Replace)).rejects(
        &UpdateIp::request(IP)?
            .with(UpdateIp::TAGS, &["blue"])?
            .with_null(UpdateIp::LB_ID)?,
        ContractError::Intent,
    );
    refused(
        SetAcls::request(FRONT, &[])?,
        LbChange::Replace,
        ContractError::Intent,
    );
    refused(
        SetBackendServers::request(BACK, &[])?,
        LbChange::Replace,
        ContractError::Intent,
    );
    Ok(())
}

#[test]
fn allocation_attachment_and_owner_constraints() -> Result<()> {
    refused(
        CreateIp::request()?,
        LbChange::Provision,
        ContractError::Scope,
    );
    refused(
        CreateLb::request("edge", true, "LB-S")?.with(CreateLb::ORGANIZATION_ID, ORG)?,
        LbChange::Provision,
        ContractError::Scope,
    );
    refused(
        CreateLb::request("edge", true, "LB-S")?
            .with(CreateLb::PROJECT_ID, PROJECT)?
            .with(CreateLb::IP_IDS, &[IP])?,
        LbChange::Provision,
        ContractError::Combination,
    );
    refused(
        CreateLb::request("edge", false, "LB-S")?
            .with(CreateLb::PROJECT_ID, PROJECT)?
            .with(CreateLb::IP_ID, IP)?
            .with(CreateLb::IPAM_IP_IDS, &[NET])?,
        LbChange::Provision,
        ContractError::Combination,
    );
    refused(
        UpdateIp::request(IP)?,
        LbChange::Replace,
        ContractError::Missing,
    );
    refused(
        UpdateIp::request(IP)?.with(UpdateIp::REVERSE, "a.example\r\nbad")?,
        LbChange::Replace,
        ContractError::Value,
    );
    refused(
        AttachIpamIP::request(LB, &[IP, IP])?,
        LbChange::Add,
        ContractError::Duplicate,
    );
    refused(
        AttachPrivateNetwork::request(LB, NET)?
            .with(AttachPrivateNetwork::IPAM_IDS, &[IP, BACK])?,
        LbChange::Add,
        ContractError::Limit,
    );
    refused(
        MigrateLb::request(LB, "")?,
        LbChange::Resize,
        ContractError::Value,
    );
    Ok(())
}

#[test]
fn weak_tls_must_be_reviewed_and_effects_are_independent() -> Result<()> {
    let old = CreateLb::request("edge", true, "LB-S")?
        .with(CreateLb::PROJECT_ID, PROJECT)?
        .with(
            CreateLb::SSL_COMPATIBILITY_LEVEL,
            "ssl_compatibility_level_old",
        )?;
    let choice = review(&old, LbChange::Provision);
    approved(choice).rejects(&old, ContractError::Intent);
    let cx = approved(choice.weaker_tls());
    let client = cx.client::<CreateLb>(&[]);
    let audited = client.prepare(&old, cx.intent)?;
    assert!(
        audited
            .review(decision(Risk::Mutation), &mut PlanStorage::new())
            .is_err()
    );
    let backend = UpdateBackend::request(BACK, "web", "http", 443, "leastconn", "none")?
        .with(UpdateBackend::IGNORE_SSL_SERVER_VERIFY, true)?;
    let evidence = review(&backend, LbChange::Replace).weaker_tls();
    approved(evidence).rejects(&backend, ContractError::Combination);
    let backend = backend.with(UpdateBackend::SSL_BRIDGING, true)?;
    let evidence = review(&backend, LbChange::Replace);
    approved(evidence).rejects(&backend, ContractError::Intent);
    let cx = approved(evidence.weaker_tls());
    let _ = cx
        .client::<UpdateBackend>(&[])
        .prepare(&backend, cx.intent)?;
    Ok(())
}
