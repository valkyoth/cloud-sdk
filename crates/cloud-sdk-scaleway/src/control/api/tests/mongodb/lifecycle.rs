use super::*;

pub(super) fn engines() -> Result<ControlResponse<v1::ListVersions>> {
    Ok(scope().exchange(v1::ListVersions::request()?,Method::Get,
        &format!("{V1}/versions"),None,
        r#"{"versions":[{"version":"7.0","released_at":"2024-01-01T00:00:00Z"},{"version":"8.0","end_of_life_at":"2028-01-01T00:00:00Z"}],"total_count":2}"#))
}

#[test]
fn provision_v1_three_nodes_explicit_public_administrator() -> Result<()> {
    use v1::*;
    let catalog = nodes()?;
    let versions = engines()?;
    let disk = VolumeInput::object()?
        .with(VolumeInput::TYPE_, "sbs_5k")?
        .with(VolumeInput::SIZE_BYTES, 10 * GB)?;
    let exposure = EndpointSpecPublicNetworkDetails::object()?;
    let endpoint = EndpointSpec::object()?.with(EndpointSpec::PUBLIC_NETWORK, &exposure)?;
    let endpoints = [&endpoint];
    let new = || {
        CreateInstance::request(CreateInstanceFields {
            project_id: PROJECT,
            name: "orders",
            version: "7.0",
            node_amount: 3,
            node_type: NODE,
            user_name: "owner",
            password: "fixture-only",
            volume: &disk,
            endpoints: &endpoints,
        })?
        .with(CreateInstance::TAGS, &["prod", "team=api"])
    };
    let _ = exchange!(
        new()?,
        |r| r
            .nodes(&catalog)
            .versions(&versions, now())
            .change(Change::CreateInstance { public: true }),
        Post,
        &format!("{V1}/instances"),
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","name":"orders","version":"7.0","tags":["prod","team=api"],"node_amount":3,"node_type":"{NODE}","user_name":"owner","password":"fixture-only","volume":{{"type":"sbs_5k","size_bytes":10000000000}},"endpoints":[{{"public_network":{{}}}}]}}"#
        )),
        &instance().replace("ready", "provisioning")
    );
    Ok(())
}

#[test]
fn provision_alpha_single_private_endpoint() -> Result<()> {
    use CreateInstanceRequestVolumeDetails as Disk;
    use alpha::*;
    let catalog = alpha_nodes()?;
    let versions = scope().exchange(
        ListVersions::request()?,
        Method::Get,
        &format!("{ALPHA}/versions"),
        None,
        r#"{"versions":[{"version":"7.0.12","end_of_life_at":null}],"total_count":1}"#,
    );
    let disk = Disk::object()?
        .with(Disk::VOLUME_TYPE, "sbs_5k")?
        .with(Disk::VOLUME_SIZE, 10 * GB)?;
    let network = EndpointSpecPrivateNetworkDetails::object()?.with(
        EndpointSpecPrivateNetworkDetails::PRIVATE_NETWORK_ID,
        NETWORK,
    )?;
    let endpoint = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &network)?;
    let endpoints = [&endpoint];
    let new = || {
        CreateInstance::request(CreateInstanceFields {
            project_id: PROJECT,
            name: "orders",
            version: "7.0.12",
            node_number: 1,
            node_type: NODE,
            user_name: "owner",
            password: "fixture-only",
            volume: &disk,
            endpoints: &endpoints,
        })?
        .with(CreateInstance::TAGS, &["prod"])
    };
    let _ = exchange!(
        new()?,
        |r| r
            .alpha_nodes(&catalog)
            .alpha_versions(&versions, now())
            .change(Change::CreateInstance { public: false }),
        Post,
        &format!("{ALPHA}/instances"),
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","name":"orders","version":"7.0.12","tags":["prod"],"node_number":1,"node_type":"{NODE}","user_name":"owner","password":"fixture-only","volume":{{"volume_size":10000000000,"volume_type":"sbs_5k"}},"endpoints":[{{"private_network":{{"private_network_id":"{NETWORK}"}}}}]}}"#
        )),
        &legacy()
    );
    Ok(())
}

#[test]
fn topology_upgrade_policy_and_teardown() -> Result<()> {
    use v1::UpdateInstance as Update;
    let db = parent()?;
    let versions = engines()?;
    let path = format!("{V1}/instances/{ID}");
    let target = instance().replace("orders","renamed").replace(
        r#""upgradable_versions""#,
        r#""snapshot_schedule":{"enabled":true,"frequency_hours":6,"retention_days":8},"upgradable_versions""#);
    let _ = exchange!(
        Update::request(ID)?
            .with(Update::NAME, "renamed")?
            .with(Update::TAGS, &["prod", "team=api"])?
            .with(Update::SNAPSHOT_SCHEDULE_FREQUENCY_HOURS, 6)?
            .with(Update::SNAPSHOT_SCHEDULE_RETENTION_DAYS, 8)?
            .with(Update::IS_SNAPSHOT_SCHEDULE_ENABLED, true)?,
        |r| r
            .instance(&db)
            .change(Change::UpdateInstance { schedule: true }),
        Patch,
        &path,
        Some(
            r#"{"name":"renamed","tags":["prod","team=api"],"snapshot_schedule_frequency_hours":6,"snapshot_schedule_retention_days":8,"is_snapshot_schedule_enabled":true}"#
        ),
        &target
    );
    let _ = exchange!(
        v1::UpgradeInstance::request(ID)?.with(v1::UpgradeInstance::VERSION, "8.0")?,
        |r| r
            .instance(&db)
            .versions(&versions, now())
            .change(Change::UpgradeInstance),
        Post,
        &format!("{path}/upgrade"),
        Some(r#"{"version":"8.0"}"#),
        &instance().replace("7.0", "8.0")
    );
    let types = nodes()?;
    let _ = exchange!(
        v1::UpgradeInstance::request(ID)?.with(v1::UpgradeInstance::VOLUME_SIZE_BYTES, 20 * GB)?,
        |r| r
            .instance(&db)
            .nodes(&types)
            .change(Change::UpgradeInstance),
        Post,
        &format!("{path}/upgrade"),
        Some(r#"{"volume_size_bytes":20000000000}"#),
        &instance().replace("10000000000", "20000000000")
    );
    let _ = exchange!(
        v1::DeleteInstance::request(ID)?,
        |r| r.instance(&db).change(Change::DeleteInstance),
        Delete,
        &path,
        None,
        &instance().replace("ready", "deleting")
    );
    Ok(())
}

#[test]
fn alpha_volume_upgrade_and_label_patch() -> Result<()> {
    use alpha::UpdateInstance as Update;
    let db = alpha_parent()?;
    let path = format!("{ALPHA}/instances/{ID}");
    let _ = exchange!(
        Update::request(ID)?
            .with(Update::NAME, "renamed")?
            .with(Update::TAGS, &[])?,
        |r| r
            .alpha_instance(&db)
            .change(Change::UpdateInstance { schedule: false }),
        Patch,
        &path,
        Some(r#"{"name":"renamed","tags":[]}"#),
        &legacy()
            .replace("orders", "renamed")
            .replace(r#"["prod"]"#, "[]")
    );
    let types = alpha_nodes()?;
    let _ = exchange!(
        alpha::UpgradeInstance::request(ID, 20 * GB)?,
        |r| r
            .alpha_instance(&db)
            .alpha_nodes(&types)
            .change(Change::UpgradeInstance),
        Post,
        &format!("{path}/upgrade"),
        Some(r#"{"volume_size":20000000000}"#),
        &legacy().replace("ready", "configuring")
    );
    let _ = exchange!(
        alpha::DeleteInstance::request(ID)?,
        |r| r.alpha_instance(&db).change(Change::DeleteInstance),
        Delete,
        &path,
        None,
        &legacy().replace("ready", "deleting")
    );
    Ok(())
}

#[test]
fn explicit_network_and_verified_last_disconnect() -> Result<()> {
    use v1::*;
    let db = parent()?;
    let network = EndpointSpecPrivateNetworkDetails::object()?.with(
        EndpointSpecPrivateNetworkDetails::PRIVATE_NETWORK_ID,
        NETWORK,
    )?;
    let spec = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &network)?;
    let _ = exchange!(
        CreateEndpoint::request(ID, &spec)?,
        |r| r
            .instance(&db)
            .change(Change::CreateEndpoint { public: false }),
        Post,
        &format!("{V1}/endpoints"),
        Some(&format!(
            r#"{{"instance_id":"{ID}","endpoint":{{"private_network":{{"private_network_id":"{NETWORK}"}}}}}}"#
        )),
        &format!(
            r#"{{"id":"{COPY}","private_network":{{"private_network_id":"{NETWORK}"}},"dns_record":"orders.internal","port":27017}}"#
        )
    );
    let _ = exchange!(
        DeleteEndpoint::request(END)?,
        |r| r
            .instance(&db)
            .change(Change::DeleteEndpoint { last: true }),
        Delete,
        &format!("{V1}/endpoints/{END}"),
        None,
        ""
    );
    let old = alpha_parent()?;
    let public = alpha::EndpointSpecPublicDetails::object()?;
    let spec = alpha::EndpointSpec::object()?.with(alpha::EndpointSpec::PUBLIC, &public)?;
    let _ = exchange!(
        alpha::CreateEndpoint::request(ID, &spec)?,
        |r| r
            .alpha_instance(&old)
            .change(Change::CreateEndpoint { public: true }),
        Post,
        &format!("{ALPHA}/endpoints"),
        Some(&format!(
            r#"{{"instance_id":"{ID}","endpoint":{{"public":{{}}}}}}"#
        )),
        &format!(
            r#"{{"id":"{COPY}","public":{{}},"dns_records":["orders.example.com"],"ips":["192.0.2.1"],"port":27017}}"#
        )
    );
    let _ = exchange!(
        alpha::DeleteEndpoint::request(END)?,
        |r| r
            .alpha_instance(&old)
            .change(Change::DeleteEndpoint { last: true }),
        Delete,
        &format!("{ALPHA}/endpoints/{END}"),
        None,
        ""
    );
    Ok(())
}

pub(super) fn job() -> String {
    format!(
        r#"{{
        "id":"{JOB}","instance_id":"{ID}","region":"fr-par","status":"planned",
        "starts_at":"2025-06-20T08:00:00Z","stops_at":"2025-06-20T10:00:00Z",
        "workflow":{{"service_update":{{"service_name":"storage"}}}}
    }}"#
    )
}

#[test]
fn maintenance_binds_parent_window_and_action() -> Result<()> {
    use v1::ListMaintenances as List;
    let db = parent()?;
    let list = exchange!(
        List::request(ID)?
            .with(List::ORDER_BY, "starts_at_asc")?
            .with(List::PAGE, 1)?
            .with(List::PAGE_SIZE, 2)?,
        |r| r.instance(&db),
        Get,
        &format!("{V1}/maintenances?instance_id={ID}&order_by=starts_at_asc&page=1&page_size=2"),
        None,
        &format!(r#"{{"maintenances":[{}],"total_count":1}}"#, job())
    );
    assert_eq!(list.page().and_then(Page::total), Some(1));
    let path = format!("{V1}/maintenances/{JOB}");
    let before = exchange!(
        v1::GetMaintenance::request(JOB)?,
        |r| r.instance(&db),
        Get,
        &path,
        None,
        &job()
    );
    let _ = exchange!(
        v1::ApplyMaintenance::request(JOB)?,
        |r| r.instance(&db).change(Change::ApplyMaintenance(&before)),
        Post,
        &format!("{path}/apply"),
        Some("{}"),
        &job().replace("planned", "ongoing")
    );
    Ok(())
}
