use super::*;

#[test]
fn provision_with_borrowed_credentials_and_key() -> Result<()> {
    let password = sample_password(9);
    let encryption = EncryptionAtRestInput::object()?
        .with(EncryptionAtRestInput::ENABLED, true)?
        .with(EncryptionAtRestInput::KMS_KEY_ID, KEY)?;
    let build = || {
        CreateInstance::request("orders", "PostgreSQL-15", "alice", &password, "db-pro2-xxs")?
            .with(CreateInstance::VOLUME_SIZE, 30_000_000_000)?
            .with(CreateInstance::VOLUME_TYPE, "sbs_5k")?
            .with(CreateInstance::ENCRYPTION, &encryption)?
            .with(CreateInstance::PROJECT_ID, PROJECT)
    };
    let body = format!(
        r#"{{"project_id":"{PROJECT}","name":"orders","engine":"PostgreSQL-15","user_name":"alice","password":"{password}","node_type":"db-pro2-xxs","volume_type":"sbs_5k","volume_size":30000000000,"encryption":{{"enabled":true,"kms_key_id":"{KEY}"}}}}"#
    );
    write(
        &review(&build()?, RdbChange::Provision)
            .privileges()
            .network_change(),
        build()?,
        Method::Post,
        "instances",
        Some(&body),
        &instance(),
    );
    Ok(())
}

#[test]
fn clone_is_billed_to_same_project_but_has_its_own_id() -> Result<()> {
    let build = || CloneInstance::request(DB, "mirror");
    write(
        &review(&build()?, RdbChange::Duplicate)
            .privileges()
            .network_change(),
        build()?,
        Method::Post,
        &format!("instances/{DB}/clone"),
        Some(r#"{"name":"mirror"}"#),
        &instance().replace(DB, OTHER).replace("orders", "mirror"),
    );
    Ok(())
}

#[test]
fn retention_schedule_and_disk_upgrade_use_integer_units() -> Result<()> {
    let policy = LogsPolicyInput::object()?
        .with(LogsPolicyInput::MAX_AGE_RETENTION, 7)?
        .with(LogsPolicyInput::TOTAL_DISK_RETENTION, 10_000_000_000)?;
    let update = || {
        UpdateInstance::request(DB)?
            .with(UpdateInstance::LOGS_POLICY, &policy)?
            .with(UpdateInstance::BACKUP_SCHEDULE_FREQUENCY, 24)?
            .with(UpdateInstance::BACKUP_SCHEDULE_RETENTION, 7)?
            .with(UpdateInstance::BACKUP_SCHEDULE_START_HOUR, 0)
    };
    let response = instance().replace(
        r#""settings":"#,
        r#""logs_policy":{"max_age_retention":7,"total_disk_retention":"10000000000"},"settings":"#,
    );
    write(
        &review(&update()?, RdbChange::Configure).retention(time(END), None),
        update()?,
        Method::Patch,
        &format!("instances/{DB}"),
        Some(
            r#"{"backup_schedule_frequency":24,"backup_schedule_retention":7,"logs_policy":{"max_age_retention":7,"total_disk_retention":10000000000},"backup_schedule_start_hour":0}"#,
        ),
        &response,
    );
    let upgrade =
        || UpgradeInstance::request(DB)?.with(UpgradeInstance::VOLUME_SIZE, 30_000_000_000);
    let disk = RdbEvidence::Volume {
        instance: id(DB),
        current: 20_000_000_000,
        maximum: 40_000_000_000,
        chunk: 1_000_000_000,
    };
    write(
        &review(&upgrade()?, RdbChange::Upgrade)
            .interruption()
            .evidence(disk),
        upgrade()?,
        Method::Post,
        &format!("instances/{DB}/upgrade"),
        Some(r#"{"volume_size":30000000000}"#),
        &instance(),
    );
    Ok(())
}

#[test]
fn maintenance_restart_renew_and_delete() -> Result<()> {
    let path = format!("instances/{DB}");
    let window = RdbEvidence::Maintenance {
        instance: id(DB),
        start: time(START),
        stop: time(EXPIRES),
        now: time(END),
    };
    let apply = || ApplyInstanceMaintenance::request(DB);
    write(
        &review(&apply()?, RdbChange::Maintenance)
            .interruption()
            .evidence(window),
        apply()?,
        Method::Post,
        &format!("{path}/apply-maintenance"),
        Some("{}"),
        &format!(
            r#"{{"status":"ongoing","starts_at":"{START}","stops_at":"{EXPIRES}","is_applicable":false}}"#
        ),
    );
    let restart = || RestartInstance::request(DB);
    write(
        &review(&restart()?, RdbChange::Restart).interruption(),
        restart()?,
        Method::Post,
        &format!("{path}/restart"),
        Some("{}"),
        &instance().replace("ready", "restarting"),
    );
    let renew = || RenewInstanceCertificate::request(DB);
    write(
        &review(&renew()?, RdbChange::Renew).interruption(),
        renew()?,
        Method::Post,
        &format!("{path}/renew-certificate"),
        Some("{}"),
        "",
    );
    let remove = || DeleteInstance::request(DB);
    write(
        &review(&remove()?, RdbChange::Delete)
            .interruption()
            .network_change()
            .retention(time(END), None),
        remove()?,
        Method::Delete,
        &path,
        None,
        &instance().replace("ready", "deleting"),
    );
    Ok(())
}

#[test]
fn encryption_create_and_upgrade_targets_cannot_be_substituted() -> Result<()> {
    let password = sample_password(9);
    let encrypted = EncryptionAtRestInput::object()?
        .with(EncryptionAtRestInput::ENABLED, true)?
        .with(EncryptionAtRestInput::KMS_KEY_ID, KEY)?;
    let invalid = EncryptionAtRestInput::object()?
        .with(EncryptionAtRestInput::ENABLED, false)?
        .with(EncryptionAtRestInput::KMS_KEY_ID, KEY)?;
    let build = || {
        CreateInstance::request("orders", "PostgreSQL-15", "alice", &password, "db-pro2-xxs")?
            .with(CreateInstance::PROJECT_ID, PROJECT)
    };
    let req = build()?.with(CreateInstance::ENCRYPTION, &encrypted)?;
    let proof = review(&req, RdbChange::Provision)
        .privileges()
        .network_change();
    delivery::rejected_redacting(&req, &proof, &instance().replace(KEY, OTHER), &password)?;
    let request = build()?.with(CreateInstance::ENCRYPTION, &invalid)?;
    approved(
        &review(&request, RdbChange::Provision)
            .privileges()
            .network_change(),
    )
    .rejects(&request, ContractError::Combination);
    let req = build()?
        .with(CreateInstance::VOLUME_TYPE, "lssd")?
        .with(CreateInstance::VOLUME_SIZE, 1)?;
    approved(
        &review(&req, RdbChange::Provision)
            .privileges()
            .network_change(),
    )
    .rejects(&req, ContractError::Combination);
    let first = UpgradeInstance::request(DB)?.with(UpgradeInstance::NODE_TYPE, "db-pro2-xs")?;
    let changed = UpgradeInstance::request(DB)?.with(UpgradeInstance::NODE_TYPE, "db-pro2-xl")?;
    approved(&review(&first, RdbChange::Upgrade).interruption())
        .rejects(&changed, ContractError::Intent);
    Ok(())
}

#[test]
fn major_upgrade_is_an_explicit_version_and_endpoint_decision() -> Result<()> {
    let workflow = UpgradeInstanceRequestMajorUpgradeWorkflow::object()?
        .with(
            UpgradeInstanceRequestMajorUpgradeWorkflow::UPGRADABLE_VERSION_ID,
            VERSION,
        )?
        .with(
            UpgradeInstanceRequestMajorUpgradeWorkflow::WITH_ENDPOINTS,
            true,
        )?;
    let build =
        || UpgradeInstance::request(DB)?.with(UpgradeInstance::MAJOR_UPGRADE_WORKFLOW, &workflow);
    let req = build()?;
    let proof = review(&req, RdbChange::Upgrade)
        .interruption()
        .network_change()
        .privileges();
    approved(&proof.evidence(RdbEvidence::Version(id(DB), id(OTHER))))
        .rejects(&req, ContractError::Scope);
    let approved_version = proof.evidence(RdbEvidence::Version(id(DB), id(VERSION)));
    let cx = approved(&approved_version);
    let client = cx.client::<UpgradeInstance>(&[]);
    let prepared = client.prepare(&req, cx.intent)?;
    let expected = format!(
        r#"{{"major_upgrade_workflow":{{"upgradable_version_id":"{VERSION}","with_endpoints":true}}}}"#
    );
    prepared.inspect(|_, _, body| assert_eq!(body, Some(expected.as_bytes())))?;
    let other = UpgradeInstance::request(DB)?.with(UpgradeInstance::ENABLE_HA, true)?;
    cx.rejects(&other, ContractError::Intent);
    Ok(())
}

#[test]
fn growth_is_positive_aligned_and_within_the_reviewed_offer() -> Result<()> {
    for (size, chunk) in [
        (0, 10),
        (10, 10),
        (21, 10),
        (50, 10),
        (30, 0),
        (u64::MAX, 10),
    ] {
        let req = UpgradeInstance::request(DB)?.with(UpgradeInstance::VOLUME_SIZE, size)?;
        let disk = RdbEvidence::Volume {
            instance: id(DB),
            current: 20,
            maximum: 40,
            chunk,
        };
        approved(
            &review(&req, RdbChange::Upgrade)
                .interruption()
                .evidence(disk),
        )
        .rejects(&req, ContractError::Value);
    }
    for req in [
        UpgradeInstance::request(DB)?.with(UpgradeInstance::ENABLE_HA, false)?,
        UpgradeInstance::request(DB)?.with(UpgradeInstance::ENABLE_ENCRYPTION, false)?,
        UpgradeInstance::request(DB)?.with(UpgradeInstance::HIGH_AVAILABILITY_MODE, "disabled")?,
    ] {
        approved(&review(&req, RdbChange::Upgrade).interruption())
            .rejects(&req, ContractError::Value);
    }
    Ok(())
}

#[test]
fn maintenance_interval_is_half_open_and_schedule_is_not_implicit() -> Result<()> {
    let req = ApplyInstanceMaintenance::request(DB)?;
    for now in [START, EXPIRES] {
        let window = RdbEvidence::Maintenance {
            instance: id(DB),
            start: time(END),
            stop: time(EXPIRES),
            now: time(now),
        };
        approved(
            &review(&req, RdbChange::Maintenance)
                .interruption()
                .evidence(window),
        )
        .rejects(&req, ContractError::Intent);
    }
    let req = UpdateInstance::request(DB)?;
    approved(&review(&req, RdbChange::Configure)).rejects(&req, ContractError::Missing);
    let req = UpdateInstance::request(DB)?.with(UpdateInstance::BACKUP_SCHEDULE_START_HOUR, 24)?;
    approved(&review(&req, RdbChange::Configure)).rejects(&req, ContractError::Value);
    let req = UpdateInstance::request(DB)?
        .with(UpdateInstance::IS_BACKUP_SCHEDULE_DISABLED, true)?
        .with(UpdateInstance::BACKUP_SCHEDULE_FREQUENCY, 24)?;
    approved(&review(&req, RdbChange::Configure)).rejects(&req, ContractError::Combination);
    let req = UpdateInstance::request(DB)?.with(UpdateInstance::BACKUP_SCHEDULE_RETENTION, 1)?;
    approved(&review(&req, RdbChange::Configure).retention(time(END), Some(time(EXPIRES))))
        .rejects(&req, ContractError::Intent);
    Ok(())
}

#[test]
fn echoed_tags_and_initialization_settings_cannot_be_substituted() -> Result<()> {
    let request = UpdateInstance::request(DB)?.with(UpdateInstance::TAGS, &["staging"])?;
    delivery::rejected(
        &request,
        &review(&request, RdbChange::Configure),
        &instance(),
    )?;
    let item = InstanceSettingInput::object()?
        .with(InstanceSettingInput::NAME, "custom_setting")?
        .with(InstanceSettingInput::VALUE, "off")?;
    let settings = [&item];
    let password = sample_password(9);
    let req =
        CreateInstance::request("orders", "PostgreSQL-15", "alice", &password, "db-pro2-xxs")?
            .with(CreateInstance::PROJECT_ID, PROJECT)?
            .with(CreateInstance::INIT_SETTINGS, &settings)?;
    let proof = review(&req, RdbChange::Provision)
        .network_change()
        .privileges();
    let result = instance()
        .replace("settings", "init_settings")
        .replace("future_setting", "custom_setting");
    delivery::rejected_redacting(&req, &proof, &result, &password)?;
    Ok(())
}
