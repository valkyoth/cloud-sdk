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

#[test]
fn version_catalog_with_regional_srns_and_kubelet_metadata() -> Result<()> {
    // Reduced synthetic shape of Scaleway CLI v2.69.0's k8s version list.
    let body = r#"{"versions":[{
        "name":"1.37.4","label":"Kubernetes 1.37.4","region":"fr-par",
        "srn":"srn://k8s.scw.eu/regions/fr-par/versions/1.37.4",
        "available_cnis":["cilium","cilium_native","calico","kilo","none"],
        "available_feature_gates":[],"available_admission_plugins":[],
        "available_kubelet_args":{
            "memorySwap.swapBehavior":"enum:LimitedSwap|NoSwap",
            "evictionSoft":"map[string]string"
        },
        "released_at":"2026-08-26T00:00:00Z","deprecated_at":null,
        "end_of_life_at":"2027-10-28T00:00:00Z","additional_components":{}
    }]}"#;
    let case = Case {
        locality: Locality::Regional(Region::FrPar),
        ..Case::default()
    };
    let path = format!("{ROOT}/versions");
    let reply = case.exchange(ListVersions::request()?, Method::Get, &path, None, body);
    let list = reply
        .data()?
        .get(ListVersionsResponse::VERSIONS)?
        .required()?;
    let item = list.iter().next().ok_or(ContractError::Missing)??;
    assert!(matches!(item.get(Version::DEPRECATED_AT)?, Presence::Null));
    let args = item.get(Version::AVAILABLE_KUBELET_ARGS)?.required()?;
    let mut swap = false;
    args.visit(|key, value| {
        if key == "memorySwap.swapBehavior" {
            swap = value.inspect(|v| v == "enum:LimitedSwap|NoSwap")?;
        }
        Ok(())
    })?;
    assert!(swap);
    for invalid in [
        body.replace("/versions/1.37.4", "/versions/1.37.5"),
        body.replace("/regions/fr-par/", "/regions/nl-ams/"),
        body.replace(r#""map[string]string""#, "false"),
    ] {
        case.rejects_body(&ListVersions::request()?, &path, &invalid);
    }
    Ok(())
}

#[test]
fn cluster_type_catalog_with_regional_srns_and_commitments() -> Result<()> {
    // Synthetic wire values for the shared and dedicated offers in the CLI guide.
    let body = r#"{"total_count":"8","cluster_types":[{
        "name":"kapsule","region":"fr-par","availability":"available",
        "srn":"srn://k8s.scw.eu/regions/fr-par/cluster-types/kapsule",
        "max_nodes":150,"commitment_delay":null,"dedicated":false,
        "memory":4294967296,"resiliency":"standard","sla":0
    },{
        "name":"kapsule-dedicated-4","region":"fr-par","availability":"available",
        "srn":"srn://k8s.scw.eu/regions/fr-par/cluster-types/kapsule-dedicated-4",
        "max_nodes":250,"commitment_delay":"2592000s","dedicated":true,
        "memory":"4294967296","resiliency":"high_availability","sla":99.5,
        "audit_logs_supported":true
    },{
        "name":"kapsule-dedicated-8","region":"fr-par","availability":"available",
        "srn":"srn://k8s.scw.eu/regions/fr-par/cluster-types/kapsule-dedicated-8",
        "max_nodes":500,"commitment_delay":"2592000s","dedicated":true,
        "memory":8589934592,"resiliency":"high_availability","sla":99.5
    }]}"#;
    let case = Case {
        locality: Locality::Regional(Region::FrPar),
        ..Case::default()
    };
    let path = format!("{ROOT}/cluster-types?page_size=3");
    let request = || ListClusterTypes::request()?.with(ListClusterTypes::PAGE_SIZE, 3);
    let reply = case.exchange(request()?, Method::Get, &path, None, body);
    assert_eq!(reply.page().and_then(Page::total), Some(8));
    let list = reply
        .data()?
        .get(ListClusterTypesResponse::CLUSTER_TYPES)?
        .required()?;
    assert_eq!(list.len(), 3);
    for (item, gib) in list.iter().zip([4_u64, 4, 8]) {
        let item = item?;
        assert_eq!(item.get(ClusterType::MEMORY)?.required()?, gib << 30);
        let delay = item.get(ClusterType::COMMITMENT_DELAY)?;
        if item.get(ClusterType::DEDICATED)?.required()? {
            assert!(delay.required()?.inspect(|s| s == "2592000s")?);
        } else {
            assert!(matches!(delay, Presence::Null));
        }
    }
    for invalid in [
        body.replace(
            "/cluster-types/kapsule-dedicated-4",
            "/cluster-types/kapsule",
        ),
        body.replace("/regions/fr-par/", "/regions/it-mil/"),
        body.replace("2592000s", "-1s"),
    ] {
        case.rejects_body(&request()?, &path, &invalid);
    }
    Ok(())
}

// Exercise intent independently: a structural rejection must not mask a
// product policy that would trust the wrong scope or a malformed identity.
fn catalog_policy<O: Operation>(c: Case<'_>, request: &Record<'_, O>, body: &str) -> Result<()> {
    let client = c.client::<O>(&[]);
    let subject = intent::Subject {
        destination: client.destination(),
        fields: &request.values,
        intent: c.intent,
    };
    let data = ok(crate::wire::json::decode(body.as_bytes(), 4096));
    subject.check_result(&O::SPEC, &data)
}

fn reject_catalog<O: Operation>(c: Case<'_>, request: &Record<'_, O>, path: &str, body: &str) {
    assert!(catalog_policy(c, request, body).is_err(), "{}", O::ID);
    c.rejects_body(request, path, body);
}

const VERSION_ENTRY: &str =
    r#"{"name":"1.37.4","region":"fr-par","srn":"","available_cnis":["cilium","future_cni"]}"#;
const TYPE_ENTRY: &str =
    r#"{"name":"kapsule","region":"","srn":"","availability":"future_stock","max_nodes":150}"#;

fn versions(entry: &str) -> String {
    format!(r#"{{"versions":[{entry}]}}"#)
}

#[test]
fn listed_catalog_echoes_can_be_unavailable_without_changing_request_scope() -> Result<()> {
    let c = Case {
        account: AccountScope::Unscoped,
        locality: Locality::Regional(Region::FrPar),
        ..Case::default()
    };
    let result = c.exchange(
        ListVersions::request()?,
        Method::Get,
        &format!("{ROOT}/versions"),
        None,
        &versions(VERSION_ENTRY),
    );
    let rows = result
        .data()?
        .get(ListVersionsResponse::VERSIONS)?
        .required()?;
    let version = rows.iter().next().ok_or(ContractError::Missing)??;
    assert!(
        version
            .get(Version::SRN)?
            .required()?
            .inspect(str::is_empty)?
    );
    let result = c.exchange(
        ListClusterTypes::request()?,
        Method::Get,
        &format!("{ROOT}/cluster-types"),
        None,
        &page("cluster_types", TYPE_ENTRY),
    );
    let types = result
        .data()?
        .get(ListClusterTypesResponse::CLUSTER_TYPES)?
        .required()?;
    let typ = types.iter().next().ok_or(ContractError::Missing)??;
    assert!(
        typ.get(ClusterType::REGION)?
            .required()?
            .inspect(str::is_empty)?
    );
    assert!(
        typ.get(ClusterType::SRN)?
            .required()?
            .inspect(str::is_empty)?
    );
    Ok(())
}

#[test]
fn catalog_policy_distinguishes_unavailable_and_contradictory_evidence() -> Result<()> {
    let c = cx();
    let version = ListVersions::request()?;
    let types = ListClusterTypes::request()?;
    catalog_policy(c, &version, &versions(VERSION_ENTRY))?;
    catalog_policy(c, &types, &page("cluster_types", TYPE_ENTRY))?;

    for bad in [
        VERSION_ENTRY.replace("fr-par", ""),
        VERSION_ENTRY.replace("fr-par", "nl-ams"),
        VERSION_ENTRY.replace(r#""fr-par""#, "null"),
        VERSION_ENTRY.replace(r#""region":"fr-par","#, ""),
        VERSION_ENTRY.replace(r#""srn":"""#, r#""srn":null"#),
        VERSION_ENTRY.replace(r#""srn":"""#, r#""srn":" ""#),
        VERSION_ENTRY.replace("1.37.4", "latest"),
        VERSION_ENTRY.replace(r#""srn":"""#, r#""srn":false"#),
        VERSION_ENTRY.replace(r#""srn":"""#, r#""srn":"","project_id":"""#),
    ] {
        reject_catalog(c, &version, &format!("{ROOT}/versions"), &versions(&bad));
    }
    for bad in [
        TYPE_ENTRY.replace(r#""region":"""#, r#""region":"pl-waw""#),
        TYPE_ENTRY.replace(r#""region":"""#, r#""region":"unknown""#),
        TYPE_ENTRY.replace(r#""region":"""#, r#""region":null"#),
        TYPE_ENTRY.replace(r#""region":"""#, r#""region":false"#),
        TYPE_ENTRY.replace(r#""region":"","#, ""),
        TYPE_ENTRY.replace(r#""srn":"""#, r#""srn":null"#),
        TYPE_ENTRY.replace(r#""srn":"""#, r#""srn":"invalid""#),
        TYPE_ENTRY.replace(
            r#""srn":"""#,
            r#""srn":"srn://k8s.scw.eu/regions/nl-ams/cluster-types/kapsule""#,
        ),
        TYPE_ENTRY.replace(r#""srn":"""#, r#""srn":"","organization_id":"""#),
        TYPE_ENTRY.replace("150", "0"),
    ] {
        reject_catalog(
            c,
            &types,
            &format!("{ROOT}/cluster-types"),
            &page("cluster_types", &bad),
        );
    }
    let body = page("cluster_types", TYPE_ENTRY).replacen('{', r#"{"region":"","#, 1);
    reject_catalog(c, &types, &format!("{ROOT}/cluster-types"), &body);
    Ok(())
}

#[test]
fn catalog_policy_keeps_get_and_cluster_specific_routes_strict() -> Result<()> {
    let get = GetVersion::request("1.37.4")?;
    reject_catalog(
        cx(),
        &get,
        &format!("{ROOT}/versions/1.37.4"),
        VERSION_ENTRY,
    );
    let path = format!("{ROOT}/clusters/{CLUSTER}");
    reject_catalog(
        approved(&review::<ListClusterAvailableVersions>()),
        &ListClusterAvailableVersions::request(CLUSTER)?,
        &format!("{path}/available-versions"),
        &versions(VERSION_ENTRY),
    );
    for entry in [
        TYPE_ENTRY.replace(r#""region":"""#, r#""region":"fr-par""#),
        TYPE_ENTRY.replace(r#""srn":"","#, ""),
    ] {
        reject_catalog(
            approved(&review::<ListClusterAvailableTypes>()),
            &ListClusterAvailableTypes::request(CLUSTER)?,
            &format!("{path}/available-types"),
            &page("cluster_types", &entry),
        );
    }
    Ok(())
}
