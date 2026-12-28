use super::*;

#[test]
fn regional_and_cluster_specific_catalogs() -> Result<()> {
    let offer = r#"{"name":"kapsule","availability":"available","max_nodes":150,"region":"fr-par","dedicated":false}"#;
    let version = r#"{"name":"1.31.2","region":"fr-par","available_cnis":["cilium","calico"],"available_kubelet_args":{"max-pods":"110"},"additional_components":{"coredns":{"version":"1.11.3"}}}"#;
    let versions = format!(r#"{{"versions":[{version}]}}"#);
    let list = cx().exchange(
        ListClusterTypes::request()?
            .with(ListClusterTypes::PAGE, 1)?
            .with(ListClusterTypes::PAGE_SIZE, 10)?,
        Method::Get,
        &format!("{ROOT}/cluster-types?page=1&page_size=10"),
        None,
        &page("cluster_types", offer),
    );
    assert_eq!(list.page().and_then(Page::total), Some(1));
    let _ = cx().exchange(
        ListVersions::request()?,
        Method::Get,
        &format!("{ROOT}/versions"),
        None,
        &versions,
    );
    let _ = cx().exchange(
        GetVersion::request("1.31.2")?,
        Method::Get,
        &format!("{ROOT}/versions/1.31.2"),
        None,
        version,
    );
    let base = format!("{ROOT}/clusters/{CLUSTER}");
    let _ = approved(&review::<ListClusterAvailableTypes>()).exchange(
        ListClusterAvailableTypes::request(CLUSTER)?,
        Method::Get,
        &format!("{base}/available-types"),
        None,
        &page("cluster_types", offer),
    );
    let _ = approved(&review::<ListClusterAvailableVersions>()).exchange(
        ListClusterAvailableVersions::request(CLUSTER)?,
        Method::Get,
        &format!("{base}/available-versions"),
        None,
        &versions,
    );
    Ok(())
}

#[test]
fn cluster_creation_with_inline_pool_and_custom_networks() -> Result<()> {
    let workers = CreateClusterRequestPoolConfig::object("workers", TYPE, 3)?
        .with(CreateClusterRequestPoolConfig::ZONE, "fr-par-1")?
        .with(CreateClusterRequestPoolConfig::AUTOHEALING, true)?;
    let shapes = [KubePool::new(Zone::FrPar1, TYPE, 3)];
    let r = new_cluster().network(id(NETWORK)).pools(&shapes);
    let pools = [&workers];
    let request = CreateCluster::request("kapsule", "edge", "1.31.2", "cilium")?
        .with(CreateCluster::PROJECT_ID, PROJECT)?
        .with(CreateCluster::POOLS, &pools)?
        .with(CreateCluster::PRIVATE_NETWORK_ID, NETWORK)?
        .with(CreateCluster::POD_CIDR, "10.2.0.0/16")?
        .with(CreateCluster::SERVICE_CIDR, "172.20.0.0/24")?
        .with(CreateCluster::SERVICE_DNS_IP, "172.20.0.10")?;
    let body = format!(
        concat!(
            r#"{{"project_id":"{}","type":"kapsule","name":"edge","version":"1.31.2","cni":"cilium","#,
            r#""pools":[{{"name":"workers","node_type":"DEV1-M","size":3,"autohealing":true,"zone":"fr-par-1"}}],"#,
            r#""private_network_id":"{}","pod_cidr":"10.2.0.0/16","service_cidr":"172.20.0.0/24","service_dns_ip":"172.20.0.10"}}"#
        ),
        PROJECT, NETWORK
    );
    let networks = concat!(
        r#""pod_cidr":"10.2.0.0/16","service_cidr":"172.20.0.0/24","#,
        r#""service_dns_ip":"172.20.0.10","acl_available""#
    );
    let response = cluster()
        .replace("\"acl_available\"", networks)
        .replace("ready", "creating");
    let result = approved(&r).exchange(
        request,
        Method::Post,
        &format!("{ROOT}/clusters"),
        Some(&body),
        &response,
    );
    assert_eq!(KubeState::cluster(&result.data()?)?, KubeState::Pending);
    Ok(())
}

#[test]
fn scoped_inventory_and_lifecycle_actions() -> Result<()> {
    let path = format!("{ROOT}/clusters");
    let request = ListClusters::request()?
        .with(ListClusters::PROJECT_ID, PROJECT)?
        .with(ListClusters::PAGE_SIZE, 1)?
        .with(ListClusters::NAME, "ed")?
        .with(ListClusters::PRIVATE_NETWORK_ID, NETWORK)?
        .with(ListClusters::VERSION, "1.31")?;
    let filters = format!(
        "project_id={PROJECT}&page_size=1&name=ed&private_network_id={NETWORK}&version=1.31"
    );
    let result = cx().exchange(
        request,
        Method::Get,
        &format!("{path}?{filters}"),
        None,
        &page("clusters", &cluster()),
    );
    assert_eq!(result.page().map(Page::count), Some(1));
    let path = format!("{path}/{CLUSTER}");
    let read = cx().exchange(
        GetCluster::request(CLUSTER)?,
        Method::Get,
        &path,
        None,
        &cluster(),
    );
    assert_eq!(KubeState::cluster(&read.data()?)?, KubeState::Ready);
    let _ = approved(
        &review::<SetClusterType>()
            .disruption()
            .offer("kapsule-dedicated-4", 250, 3)
            .release("1.31.2", "cilium"),
    )
    .exchange(
        SetClusterType::request(CLUSTER, "kapsule-dedicated-4")?,
        Method::Post,
        &format!("{path}/set-type"),
        Some(r#"{"type":"kapsule-dedicated-4"}"#),
        &cluster().replace("kapsule", "kapsule-dedicated-4"),
    );
    let upgraded = approved(
        &review::<UpgradeCluster>()
            .offer("kapsule", 150, 0)
            .pools(&[KubePool::new(Zone::FrPar1, TYPE, 3)])
            .disruption()
            .upgrade("1.31.2", true)
            .release("1.32.0", "cilium"),
    )
    .exchange(
        UpgradeCluster::request(CLUSTER, "1.32.0", true)?,
        Method::Post,
        &format!("{path}/upgrade"),
        Some(r#"{"version":"1.32.0","upgrade_pools":true}"#),
        &cluster().replace("ready", "updating"),
    );
    assert_eq!(KubeState::cluster(&upgraded.data()?)?, KubeState::Pending);
    let _ = approved(
        &review::<ResetClusterAdminToken>()
            .disruption()
            .revoke_admin(),
    )
    .exchange(
        ResetClusterAdminToken::request(CLUSTER)?,
        Method::Post,
        &format!("{path}/reset-admin-token"),
        Some("{}"),
        "",
    );
    let _ = approved(
        &review::<DeleteCluster>()
            .disruption()
            .additional_resources(),
    )
    .exchange(
        DeleteCluster::request(CLUSTER, true)?,
        Method::Delete,
        &format!("{path}?with_additional_resources=true"),
        None,
        &cluster().replace("ready", "deleting"),
    );
    Ok(())
}

#[test]
fn autoscaler_identity_and_maintenance_window() -> Result<()> {
    let auto = UpdateClusterRequestAutoscalerConfig::object()?
        .with(
            UpdateClusterRequestAutoscalerConfig::SCALE_DOWN_DELAY_AFTER_ADD,
            "10m",
        )?
        .with(
            UpdateClusterRequestAutoscalerConfig::SCALE_DOWN_UTILIZATION_THRESHOLD,
            0.5,
        )?
        .with(UpdateClusterRequestAutoscalerConfig::LOG_LEVEL, 2)?;
    let window = MaintenanceWindowInput::object()?
        .with(MaintenanceWindowInput::START_HOUR, 2)?
        .with(MaintenanceWindowInput::DAY, "sunday")?;
    let upgrade = UpdateClusterRequestAutoUpgrade::object()?
        .with(UpdateClusterRequestAutoUpgrade::ENABLE, true)?
        .with(UpdateClusterRequestAutoUpgrade::MAINTENANCE_WINDOW, &window)?;
    let oidc = UpdateClusterRequestOpenIDConnectConfig::object()?
        .with(
            UpdateClusterRequestOpenIDConnectConfig::ISSUER_URL,
            "https://login.example.org",
        )?
        .with(
            UpdateClusterRequestOpenIDConnectConfig::CLIENT_ID,
            "example",
        )?;
    let request = UpdateCluster::request(CLUSTER)?
        .with(UpdateCluster::AUTOSCALER_CONFIG, &auto)?
        .with(UpdateCluster::AUTO_UPGRADE, &upgrade)?
        .with(UpdateCluster::OPEN_ID_CONNECT_CONFIG, &oidc)?
        .with(UpdateCluster::APISERVER_CERT_SANS, &["api.example.org"])?;
    let fields = concat!(
        r#""autoscaler_config":{"scale_down_delay_after_add":"10m","scale_down_utilization_threshold":0.5,"log_level":2},"#,
        r#""auto_upgrade":{"enable":true,"maintenance_window":{"start_hour":2,"day":"sunday"}},"#,
        r#""open_id_connect_config":{"issuer_url":"https://login.example.org","client_id":"example"},"#,
        r#""apiserver_cert_sans":["api.example.org"]"#
    );
    let response = cluster()
        .replace("\"acl_available\"", &format!(r#"{fields},"acl_available""#))
        .replace("\"enable\"", "\"enabled\"");
    let _ = approved(&review::<UpdateCluster>().disruption().control_settings()).exchange(
        request,
        Method::Patch,
        &format!("{ROOT}/clusters/{CLUSTER}"),
        Some(&format!("{{{fields}}}")),
        &response,
    );
    Ok(())
}
