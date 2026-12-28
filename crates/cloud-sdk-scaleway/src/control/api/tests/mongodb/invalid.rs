use super::*;

#[test]
fn filter_mismatch_pagination_and_cross_project_metadata() -> Result<()> {
    use v1::ListInstances as List;
    assert!(List::route(Locality::Regional(Region::NlAms)).is_err());
    scope().rejects(&List::request()?, ContractError::Scope);
    scope().rejects(
        &List::request()?.with(List::PROJECT_ID, COPY)?,
        ContractError::Scope,
    );
    scope().rejects(
        &List::request()?
            .with(List::PROJECT_ID, PROJECT)?
            .with(List::ORGANIZATION_ID, COPY)?,
        ContractError::Scope,
    );
    scope().rejects(
        &List::request()?
            .with(List::PROJECT_ID, PROJECT)?
            .with(List::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    scope().rejects(
        &List::request()?
            .with(List::PROJECT_ID, PROJECT)?
            .with(List::PAGE, 0)?,
        ContractError::Value,
    );
    let list = List::request()?
        .with(List::TAGS, &["prod"])?
        .with(List::NAME, "ord")?
        .with(List::PROJECT_ID, PROJECT)?
        .with(List::PAGE_SIZE, 1)?;
    let path = format!("{V1}/instances?tags=prod&name=ord&project_id={PROJECT}&page_size=1");
    for entry in [
        instance().replace(PROJECT, ORG),
        instance().replace(ORG, COPY),
        instance().replace("project_id", "unknown"),
        instance().replace("orders", "missing"),
        instance().replace("prod", "stale"),
        instance().replace("fr-par", "nl-ams"),
        instance().replace("node_amount\":3", "node_amount\":2"),
        instance().replace("10000000000", "0"),
        instance().replace("sbs_5k", "unknown_type"),
        instance().replace(&format!("/instances/{ID}"), &format!("/instances/{COPY}")),
        instance().replace("27017", "0"),
        instance().replace("27017", "65536"),
        instance().replace("mgdb.fr-par.scw.cloud", "example.com/path"),
        instance().replace("public_network", "public"),
        instance().replace("public_network", "other"),
        instance().replace("7.0", "7.0.12"),
        format!("{},{}", instance(), instance().replace(ID, COPY)),
    ] {
        scope().rejects_body(
            &list,
            &path,
            &format!(r#"{{"instances":[{entry}],"total_count":2}}"#),
        );
    }
    let req = v1::GetInstance::request(ID)?;
    scope().rejects_body(
        &req,
        &format!("{V1}/instances/{ID}"),
        &instance().replace(ID, COPY),
    );
    scope().rejects_body(&req, &format!("{V1}/instances/{ID}"), &legacy());
    Ok(())
}

#[test]
fn malformed_catalog_and_unauthorized_upgrade() -> Result<()> {
    let list = v1::ListNodeTypes::request()?;
    let path = format!("{V1}/node-types");
    for invalid in [
        offers().replace("1000000000}", "0}"),
        offers().replace("80000000000", "100"),
        offers().replace("disabled\":false", "disabled\":true"),
        offers().replace("16000000000", "0"),
        offers().replace("total_count\":1", "total_count\":0"),
    ] {
        scope().rejects_body(&list, &path, &invalid);
    }
    let source = parent()?;
    let catalog = nodes()?;
    use v1::UpgradeInstance as Upgrade;
    for (req, error) in [
        (Upgrade::request(ID)?, ContractError::Combination),
        (
            Upgrade::request(ID)?.with(Upgrade::VERSION, "7.0")?,
            ContractError::Value,
        ),
        (
            Upgrade::request(ID)?.with(Upgrade::VERSION, "9.0")?,
            ContractError::Intent,
        ),
        (
            Upgrade::request(ID)?
                .with(Upgrade::VOLUME_SIZE_BYTES, 20 * GB)?
                .with(Upgrade::VERSION, "8.0")?,
            ContractError::Combination,
        ),
        (
            Upgrade::request(ID)?.with(Upgrade::VOLUME_SIZE_BYTES, GB)?,
            ContractError::Value,
        ),
        (
            Upgrade::request(ID)?.with(Upgrade::VOLUME_SIZE_BYTES, 90 * GB)?,
            ContractError::Value,
        ),
        (
            Upgrade::request(ID)?.with(Upgrade::VOLUME_SIZE_BYTES, 20_000_000_001)?,
            ContractError::Value,
        ),
    ] {
        approved(
            &review(&req)
                .instance(&source)
                .nodes(&catalog)
                .change(Change::UpgradeInstance),
        )
        .rejects(&req, error);
    }
    Ok(())
}

#[test]
fn no_implicit_exposure_wrong_network_or_unconfirmed_disconnect() -> Result<()> {
    use v1::*;
    let db = parent()?;
    let public = EndpointSpecPublicNetworkDetails::object()?;
    let active = EndpointSpec::object()?.with(EndpointSpec::PUBLIC_NETWORK, &public)?;
    let bad = EndpointSpecPrivateNetworkDetails::object()?.with(
        EndpointSpecPrivateNetworkDetails::PRIVATE_NETWORK_ID,
        "not-uuid",
    )?;
    for (spec, error) in [
        (EndpointSpec::object()?, ContractError::Combination),
        (
            EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &bad)?,
            ContractError::Value,
        ),
        (
            EndpointSpec::object()?
                .with(EndpointSpec::PUBLIC_NETWORK, &public)?
                .with(EndpointSpec::PRIVATE_NETWORK, &bad)?,
            ContractError::Combination,
        ),
        (active, ContractError::Intent),
    ] {
        let request = CreateEndpoint::request(ID, &spec)?;
        approved(
            &review(&request)
                .instance(&db)
                .change(Change::CreateEndpoint { public: false }),
        )
        .rejects(&request, error);
    }
    let disk = VolumeInput::object()?
        .with(VolumeInput::TYPE_, "sbs_5k")?
        .with(VolumeInput::SIZE_BYTES, 10 * GB)?;
    let types = nodes()?;
    let req = CreateInstance::request(CreateInstanceFields {
        project_id: PROJECT,
        name: "orders",
        version: "7.0",
        node_amount: 3,
        node_type: NODE,
        user_name: "owner",
        password: "fixture-only",
        volume: &disk,
        endpoints: &[],
    })?;
    let versions = lifecycle::engines()?;
    let checked = review(&req).nodes(&types).versions(&versions, now());
    approved(&checked.change(Change::CreateInstance { public: false }))
        .rejects(&req, ContractError::Intent);
    let intent = checked.change(Change::CreateInstance { public: true });
    let cx = approved(&intent);
    let _ = cx.client::<CreateInstance>(&[]).prepare(&req, cx.intent)?;
    for (id, error) in [(END, ContractError::Intent), (COPY, ContractError::Scope)] {
        let req = DeleteEndpoint::request(id)?;
        approved(
            &review(&req)
                .instance(&db)
                .change(Change::DeleteEndpoint { last: false }),
        )
        .rejects(&req, error);
    }
    Ok(())
}

#[test]
fn schedule_and_busy_database_preconditions() -> Result<()> {
    use v1::UpdateInstance as Update;
    let db = parent()?;
    for (req, change, error) in [
        (Update::request(ID)?, false, ContractError::Missing),
        (
            Update::request(ID)?.with_null(Update::NAME)?,
            false,
            ContractError::Value,
        ),
        (
            Update::request(ID)?.with(Update::IS_SNAPSHOT_SCHEDULE_ENABLED, false)?,
            false,
            ContractError::Intent,
        ),
        (
            Update::request(ID)?.with(Update::SNAPSHOT_SCHEDULE_RETENTION_DAYS, 0)?,
            true,
            ContractError::Value,
        ),
        (
            Update::request(ID)?.with(Update::SNAPSHOT_SCHEDULE_FREQUENCY_HOURS, u32::MAX)?,
            true,
            ContractError::Value,
        ),
        (
            Update::request(ID)?.with(Update::TAGS, &["one", "one"])?,
            false,
            ContractError::Duplicate,
        ),
    ] {
        approved(
            &review(&req)
                .instance(&db)
                .change(Change::UpdateInstance { schedule: change }),
        )
        .rejects(&req, error);
    }
    for status in [
        "locked",
        "configuring",
        "snapshotting",
        "deleting",
        "future_status",
    ] {
        let busy = scope().exchange(
            v1::GetInstance::request(ID)?,
            Method::Get,
            &format!("{V1}/instances/{ID}"),
            None,
            &instance().replace("ready", status),
        );
        let req = v1::DeleteInstance::request(ID)?;
        approved(&review(&req).instance(&busy).change(Change::DeleteInstance))
            .rejects(&req, ContractError::Intent);
    }
    Ok(())
}

#[test]
fn maintenance_must_be_planned_for_the_reviewed_instance_and_workflow() -> Result<()> {
    let source = parent()?;
    let request = v1::GetMaintenance::request(JOB)?;
    let checked = review(&request).instance(&source);
    let path = format!("{V1}/maintenances/{JOB}");
    for data in [
        lifecycle::job().replace(ID, COPY),
        lifecycle::job().replace(JOB, COPY),
        lifecycle::job().replace("10:00", "07:00"),
        lifecycle::job().replace("service_update", "other"),
        lifecycle::job().replace("service_name", "other"),
    ] {
        approved(&checked).rejects_body(&request, &path, &data);
    }
    let apply = v1::ApplyMaintenance::request(JOB)?;
    for status in ["ongoing", "done", "cancelled"] {
        let job = approved(&checked).exchange(
            v1::GetMaintenance::request(JOB)?,
            Method::Get,
            &path,
            None,
            &lifecycle::job().replace("planned", status),
        );
        approved(
            &review(&apply)
                .instance(&source)
                .change(Change::ApplyMaintenance(&job)),
        )
        .rejects(&apply, ContractError::Intent);
    }
    let job = approved(&checked).exchange(
        v1::GetMaintenance::request(JOB)?,
        Method::Get,
        &path,
        None,
        &lifecycle::job(),
    );
    delivery::failed(
        approved(
            &review(&apply)
                .instance(&source)
                .change(Change::ApplyMaintenance(&job)),
        ),
        &apply,
        Method::Post,
        &format!("{path}/apply"),
        "{}",
        &lifecycle::job().replace("storage", "other"),
        false,
    )
}

#[test]
fn unavailable_retired_and_unreleased_engines_do_not_authorize_upgrade() -> Result<()> {
    let source = parent()?;
    let request = v1::UpgradeInstance::request(ID)?.with(v1::UpgradeInstance::VERSION, "8.0")?;
    let binding = review(&request)
        .instance(&source)
        .change(Change::UpgradeInstance);
    approved(&binding).rejects(&request, ContractError::Intent);
    for details in [
        r#"{"version":"8.0","end_of_life_at":"2025-06-15T00:00:00Z"}"#,
        r#"{"version":"8.0","released_at":"2029-01-01T00:00:00Z"}"#,
        r#"{"version":"7.0"}"#,
    ] {
        let listing = scope().exchange(
            v1::ListVersions::request()?,
            Method::Get,
            &format!("{V1}/versions"),
            None,
            &format!(r#"{{"versions":[{details}],"total_count":1}}"#),
        );
        approved(&binding.versions(&listing, now())).rejects(&request, ContractError::Intent);
    }
    Ok(())
}

#[test]
fn no_duplicate_attachment_or_network_change_during_rename() -> Result<()> {
    let source = parent()?;
    let public = v1::EndpointSpecPublicNetworkDetails::object()?;
    let spec = v1::EndpointSpec::object()?.with(v1::EndpointSpec::PUBLIC_NETWORK, &public)?;
    let duplicate = v1::CreateEndpoint::request(ID, &spec)?;
    approved(
        &review(&duplicate)
            .instance(&source)
            .change(Change::CreateEndpoint { public: true }),
    )
    .rejects(&duplicate, ContractError::Duplicate);
    let req = v1::UpdateInstance::request(ID)?.with(v1::UpdateInstance::NAME, "new")?;
    let checked = review(&req)
        .instance(&source)
        .change(Change::UpdateInstance { schedule: false });
    let item = instance().replace("orders", "new");
    for response in [
        item.replace(END, COPY),
        item.replace(
            r#""public_network":{}"#,
            &format!(r#""private_network":{{"private_network_id":"{NETWORK}"}}"#),
        ),
        item.replace("endpoints", "other"),
    ] {
        delivery::failed(
            approved(&checked),
            &req,
            Method::Patch,
            &format!("{V1}/instances/{ID}"),
            r#"{"name":"new"}"#,
            &response,
            false,
        )?;
    }
    Ok(())
}
