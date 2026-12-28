use super::*;

pub(super) fn create(
    cluster: &'static str,
    zone: &'static str,
    kind: &'static str,
    autoscaling: bool,
    size: u32,
    private: bool,
) -> Result<Record<'static, CreatePool>> {
    CreatePool::request(CreatePoolFields {
        cluster_id: cluster,
        name: "workers",
        node_type: kind,
        autoscaling,
        size,
        autohealing: true,
        zone,
        public_ip_disabled: private,
    })
}

pub(super) fn plan<O: Operation>() -> KubeReview<'static> {
    review::<O>()
        .offer("kapsule", 150, 4)
        .release("1.31.2", "cilium")
}

#[test]
fn provision_private_nodes_with_explicit_storage_and_protected_data() -> Result<()> {
    let path = format!("{ROOT}/clusters/{CLUSTER}/pools");
    let policy = CreatePoolRequestUpgradePolicy::object()?
        .with(CreatePoolRequestUpgradePolicy::MAX_UNAVAILABLE, 1)?
        .with(CreatePoolRequestUpgradePolicy::MAX_SURGE, 1)?;
    let shape = KubePool::new(Zone::FrPar1, TYPE, 3)
        .autoscaling(2, 7)
        .rollout(1, 1)
        .private_only()
        .placement(id(GROUP))
        .storage("sbs_5k", Some(40_000_000_000));
    let blobs = [("bootstrap", b"fixture".as_slice())];
    let request = create(CLUSTER, "fr-par-1", TYPE, true, 3, true)?
        .with(CreatePool::PLACEMENT_GROUP_ID, GROUP)?
        .with(CreatePool::MIN_SIZE, 2)?
        .with(CreatePool::MAX_SIZE, 7)?
        .with(CreatePool::UPGRADE_POLICY, &policy)?
        .with(CreatePool::ROOT_VOLUME_TYPE, "sbs_5k")?
        .with(CreatePool::ROOT_VOLUME_SIZE, 40_000_000_000)?
        .with(CreatePool::USER_DATA, &blobs)?;
    let expected = format!(
        concat!(
            r#"{{"name":"workers","node_type":"DEV1-M","placement_group_id":"{}","autoscaling":true,"size":3,"#,
            r#""min_size":2,"max_size":7,"autohealing":true,"upgrade_policy":{{"max_unavailable":1,"max_surge":1}},"#,
            r#""zone":"fr-par-1","root_volume_type":"sbs_5k","root_volume_size":40000000000,"public_ip_disabled":true,"#,
            r#""user_data":{{"bootstrap":"Zml4dHVyZQ=="}}}}"#
        ),
        GROUP
    );
    let reply = format!(
        concat!(
            r#"{{"id":"{}","cluster_id":"{}","region":"fr-par","zone":"fr-par-1","name":"workers","node_type":"DEV1-M","#,
            r#""status":"scaling","size":3,"version":"1.31.2","autoscaling":true,"min_size":2,"max_size":7,"autohealing":true,"#,
            r#""public_ip_disabled":true,"placement_group_id":"{}","root_volume_type":"sbs_5k","root_volume_size":"40000000000","#,
            r#""upgrade_policy":{{"max_unavailable":1,"max_surge":1}}}}"#
        ),
        POOL, CLUSTER, GROUP
    );
    let response = approved(
        &plan::<CreatePool>()
            .network(id(NETWORK))
            .pools(&[shape])
            .provision_user_data(),
    )
    .exchange(request, Method::Post, &path, Some(&expected), &reply);
    assert_eq!(KubeState::pool(&response.data()?)?, KubeState::Pending);
    Ok(())
}

#[test]
fn pool_lifecycle() -> Result<()> {
    let path = format!("{ROOT}/clusters/{CLUSTER}/pools");
    let list = approved(&review::<ListPools>()).exchange(
        ListPools::request(CLUSTER)?
            .with(ListPools::PAGE_SIZE, 2)?
            .with(ListPools::STATUS, "ready")?,
        Method::Get,
        &format!("{path}?page_size=2&status=ready"),
        None,
        &page("pools", &pool()),
    );
    assert_eq!(list.page().and_then(Page::total), Some(1));
    let path = format!("{ROOT}/pools/{POOL}");
    let _ = approved(&review::<GetPool>().pool(id(POOL))).exchange(
        GetPool::request(POOL)?,
        Method::Get,
        &path,
        None,
        &pool(),
    );
    let updated = pool()
        .replace("\"size\":3", "\"size\":4")
        .replace("\"status\"", r#""kubelet_args":{"max-pods":"60"},"status""#);
    let shape = KubePool::new(Zone::FrPar1, TYPE, 4);
    let _ = approved(
        &plan::<UpdatePool>()
            .pool(id(POOL))
            .pools(&[shape])
            .kubelet_overrides()
            .disruption(),
    )
    .exchange(
        UpdatePool::request(POOL)?
            .with(UpdatePool::SIZE, 4)?
            .with(UpdatePool::KUBELET_ARGS, &[("max-pods", "60")])?,
        Method::Patch,
        &path,
        Some(r#"{"size":4,"kubelet_args":{"max-pods":"60"}}"#),
        &updated,
    );
    let upgraded = approved(
        &review::<UpgradePool>()
            .offer("kapsule", 150, 4)
            .pools(&[KubePool::new(Zone::FrPar1, TYPE, 3)])
            .pool(id(POOL))
            .release("1.32.0", "cilium")
            .upgrade("1.31.2", false)
            .disruption(),
    )
    .exchange(
        UpgradePool::request(POOL, "1.32.0")?,
        Method::Post,
        &format!("{path}/upgrade"),
        Some(r#"{"version":"1.32.0"}"#),
        &pool().replace("ready", "upgrading"),
    );
    assert_eq!(KubeState::pool(&upgraded.data()?)?, KubeState::Pending);
    let _ = approved(&review::<DeletePool>().pool(id(POOL)).disruption()).exchange(
        DeletePool::request(POOL)?,
        Method::Delete,
        &path,
        None,
        &pool().replace("ready", "deleting"),
    );
    Ok(())
}

#[test]
fn replacing_reconciled_and_startup_settings() -> Result<()> {
    let path = format!("{ROOT}/pools/{POOL}");
    let _ = approved(
        &review::<SetPoolLabels>()
            .pool(id(POOL))
            .disruption()
            .replace_all(),
    )
    .exchange(
        SetPoolLabels::request(POOL, &[("example.org/role", "api")])?,
        Method::Put,
        &format!("{path}/set-labels"),
        Some(r#"{"labels":{"example.org/role":"api"}}"#),
        &pool().replace(
            "\"status\"",
            r#""labels":{"example.org/role":"api"},"status""#,
        ),
    );
    let taint = CoreV1Taint::object()?
        .with(CoreV1Taint::KEY, "dedicated")?
        .with(CoreV1Taint::VALUE, "api")?
        .with(CoreV1Taint::EFFECT, "NoSchedule")?;
    let fields = r#""taints":[{"key":"dedicated","value":"api","effect":"NoSchedule"}]"#;
    let _ = approved(
        &review::<SetPoolTaints>()
            .pool(id(POOL))
            .disruption()
            .replace_all(),
    )
    .exchange(
        SetPoolTaints::request(POOL, &[&taint])?,
        Method::Put,
        &format!("{path}/set-taints"),
        Some(&format!("{{{fields}}}")),
        &pool().replace("\"status\"", &format!(r#"{fields},"status""#)),
    );
    let _ = approved(
        &review::<SetPoolStartupTaints>()
            .pool(id(POOL))
            .disruption()
            .replace_all(),
    )
    .exchange(
        SetPoolStartupTaints::request(POOL, &[])?,
        Method::Put,
        &format!("{path}/set-startup-taints"),
        Some(r#"{"startup_taints":[]}"#),
        &pool().replace("\"status\"", r#""startup_taints":[],"status""#),
    );
    Ok(())
}
