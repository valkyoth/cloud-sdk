use super::*;

#[test]
fn upgrade_order_catalog_and_destructive_preconditions() -> Result<()> {
    for version in [
        "1",
        "1.31",
        "1.01.4",
        "1.31.0-rc.1",
        "1.31.0.1",
        "1.4294967296.0",
    ] {
        cx().rejects(&GetVersion::request(version)?, ContractError::Value);
    }
    let base = review::<UpgradeCluster>()
        .disruption()
        .upgrade("1.31.2", true);
    for version in ["1.30.3", "1.31.1", "1.31.2", "1.33.0"] {
        approved(&base.release(version, "cilium")).rejects(
            &UpgradeCluster::request(CLUSTER, version, true)?,
            ContractError::Combination,
        );
    }
    let request = UpgradeCluster::request(CLUSTER, "1.32.0", true)?;
    approved(&base).rejects(&request, ContractError::Intent);
    approved(&base.release("1.32.1", "cilium")).rejects(&request, ContractError::Scope);
    approved(&base.release("1.32.0", "unknown_cni")).rejects(&request, ContractError::Value);
    approved(&base.release("1.32.0", "none")).rejects(&request, ContractError::Intent);
    approved(&base.upgrade("1.31.2", false).release("1.32.0", "cilium"))
        .rejects(&request, ContractError::Intent);
    approved(
        &review::<UpgradePool>()
            .pool(id(POOL))
            .disruption()
            .upgrade("1.30.2", false)
            .release("1.32.0", "cilium"),
    )
    .rejects(&UpgradePool::request(POOL, "1.31.2")?, ContractError::Scope);
    approved(&review::<ResetClusterAdminToken>().disruption()).rejects(
        &ResetClusterAdminToken::request(CLUSTER)?,
        ContractError::Intent,
    );
    Ok(())
}

#[test]
fn immutable_networks_and_cni_binding() -> Result<()> {
    let plain = || {
        CreateCluster::request("kapsule", "edge", "1.31.2", "cilium")?
            .with(CreateCluster::PROJECT_ID, PROJECT)
    };
    let make = || plain()?.with(CreateCluster::PRIVATE_NETWORK_ID, NETWORK);
    approved(&new_cluster()).rejects(&plain()?, ContractError::Missing);
    let r = new_cluster().network(id(NETWORK));
    let case = approved(&r);
    case.rejects(
        &plain()?.with(CreateCluster::PRIVATE_NETWORK_ID, NODE)?,
        ContractError::Scope,
    );
    for bad in [
        "10.1.0.1/16",
        "10.1.0.0/17",
        "0.0.0.0/0",
        "172.32.0.0/16",
        "192.0.2.0/16",
        "10.0.0.0/08",
    ] {
        case.rejects(
            &make()?.with(CreateCluster::POD_CIDR, bad)?,
            ContractError::Value,
        );
    }
    case.rejects(
        &make()?
            .with(CreateCluster::POD_CIDR, "10.0.0.0/8")?
            .with(CreateCluster::SERVICE_CIDR, "10.1.1.0/24")?,
        ContractError::Combination,
    );
    for bad in ["10.0.0.0", "10.0.0.255", "10.1.1.1"] {
        case.rejects(
            &make()?
                .with(CreateCluster::SERVICE_CIDR, "10.0.0.0/24")?
                .with(CreateCluster::SERVICE_DNS_IP, bad)?,
            ContractError::Combination,
        );
    }
    approved(&r.release("1.31.2", "kilo")).rejects(&make()?, ContractError::Combination);
    let kosmos = CreateCluster::request("multicloud", "edge", "1.31.2", "kilo")?
        .with(CreateCluster::PROJECT_ID, PROJECT)?
        .with(CreateCluster::PRIVATE_NETWORK_ID, NETWORK)?;
    approved(
        &r.offer("multicloud", 150, 0)
            .release("1.31.2", "kilo")
            .network(id(NETWORK)),
    )
    .rejects(&kosmos, ContractError::Combination);
    Ok(())
}

#[test]
fn bad_control_settings_and_oidc() -> Result<()> {
    let base = review::<UpdateCluster>().disruption();
    let review = base.control_settings();
    let case = approved(&review);
    case.rejects(&UpdateCluster::request(CLUSTER)?, ContractError::Missing);
    let make = || UpdateCluster::request(CLUSTER);
    let auto = UpdateClusterRequestAutoscalerConfig::object()?
        .with(UpdateClusterRequestAutoscalerConfig::LOG_LEVEL, 5)?;
    let bad = make()?.with(UpdateCluster::AUTOSCALER_CONFIG, &auto)?;
    approved(&base).rejects(&bad, ContractError::Intent);
    case.rejects(&bad, ContractError::Value);
    for value in [-0.1, 1.1] {
        let auto = UpdateClusterRequestAutoscalerConfig::object()?.with(
            UpdateClusterRequestAutoscalerConfig::SCALE_DOWN_UTILIZATION_THRESHOLD,
            value,
        )?;
        case.rejects(
            &make()?.with(UpdateCluster::AUTOSCALER_CONFIG, &auto)?,
            ContractError::Value,
        );
    }
    for value in ["-3m", "300", "2days", "2.3.4m", "1h-10m"] {
        let auto = UpdateClusterRequestAutoscalerConfig::object()?.with(
            UpdateClusterRequestAutoscalerConfig::SCALE_DOWN_UNNEEDED_TIME,
            value,
        )?;
        case.rejects(
            &make()?.with(UpdateCluster::AUTOSCALER_CONFIG, &auto)?,
            ContractError::Value,
        );
    }
    for value in [
        "http://login.example.org",
        "https://login.example.org?q=1",
        "https://user@login.example.org",
    ] {
        let config = UpdateClusterRequestOpenIDConnectConfig::object()?
            .with(UpdateClusterRequestOpenIDConnectConfig::ISSUER_URL, value)?;
        case.rejects(
            &make()?.with(UpdateCluster::OPEN_ID_CONNECT_CONFIG, &config)?,
            ContractError::Value,
        );
    }
    let window = MaintenanceWindowInput::object()?
        .with(MaintenanceWindowInput::START_HOUR, 24)?
        .with(MaintenanceWindowInput::DAY, "sunday")?;
    let upgrade = UpdateClusterRequestAutoUpgrade::object()?
        .with(UpdateClusterRequestAutoUpgrade::MAINTENANCE_WINDOW, &window)?;
    case.rejects(
        &make()?.with(UpdateCluster::AUTO_UPGRADE, &upgrade)?,
        ContractError::Value,
    );
    case.rejects(
        &make()?.with(UpdateCluster::APISERVER_CERT_SANS, &["worker..example.org"])?,
        ContractError::Value,
    );
    Ok(())
}

#[test]
fn scoped_replies_are_validated_inside_pages() -> Result<()> {
    let path = format!("{ROOT}/clusters?project_id={PROJECT}");
    let query = ListClusters::request()?.with(ListClusters::PROJECT_ID, PROJECT)?;
    for item in [
        cluster().replace(PROJECT, NODE),
        cluster().replace(ORG, NODE),
        cluster().replace("fr-par", "nl-ams"),
        cluster().replace("/clusters/", "/pools/"),
        cluster().replace("cilium", "kilo"),
        cluster().replace("1.31.2", "latest"),
        cluster().replace(
            "\"acl_available\"",
            r#""cluster_url":"http://cluster.example.org","acl_available""#,
        ),
    ] {
        cx().rejects_body(&query, &path, &page("clusters", &item));
    }
    let duplicate = format!(
        r#"{{"clusters":[{},{}],"total_count":"2"}}"#,
        cluster(),
        cluster()
    );
    cx().rejects_body(&query, &path, &duplicate);
    Ok(())
}

#[test]
fn no_cross_product_or_cross_scope_authority() -> Result<()> {
    let r = review::<DeleteCluster>().disruption();
    let request = DeleteCluster::request(CLUSTER, false)?;
    cx().rejects(&request, ContractError::Intent);
    approved(&r).rejects(
        &DeleteCluster::request(CLUSTER, true)?,
        ContractError::Intent,
    );
    approved(&r).rejects(&DeleteCluster::request(POOL, false)?, ContractError::Scope);
    approved(&r).rejects(
        &ResetClusterAdminToken::request(CLUSTER)?,
        ContractError::Intent,
    );
    let stale = Case {
        intent: cx().intent.kubernetes(&r).accept_contract(),
        ..cx()
    };
    stale.rejects(&request, ContractError::Intent);
    let wrong = Case {
        locality: Locality::Regional(Region::NlAms),
        ..approved(&r)
    };
    wrong.rejects(&request, ContractError::Scope);
    cx().rejects(&ListClusters::request()?, ContractError::Scope);
    cx().rejects(
        &ListClusters::request()?.with(ListClusters::PROJECT_ID, ORG)?,
        ContractError::Scope,
    );
    cx().rejects(
        &ListClusters::request()?
            .with(ListClusters::PROJECT_ID, PROJECT)?
            .with(ListClusters::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    Ok(())
}
