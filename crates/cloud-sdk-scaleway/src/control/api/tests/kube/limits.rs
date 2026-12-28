use super::*;

#[test]
fn managed_rollouts_charge_every_surge_but_exclude_external_nodes() -> Result<()> {
    let target = "1.32.0";
    let r = review::<UpgradeCluster>()
        .disruption()
        .upgrade("1.31.2", true)
        .release(target, "cilium")
        .offer("kapsule", 150, 0);
    let request = UpgradeCluster::request(CLUSTER, target, true)?;
    approved(&r).rejects(&request, ContractError::Intent);
    let workers = KubePool::new(Zone::FrPar1, TYPE, 75).rollout(1, 1);
    approved(&r.pools(&[workers; 2])).rejects(&request, ContractError::Limit);
    let colocated = KubePool::new(Zone::FrPar1, TYPE, 10)
        .rollout(1, 1)
        .placement(id(GROUP));
    approved(&r.pools(&[colocated; 2])).rejects(&request, ContractError::Limit);
    let external = KubePool::new(Zone::NlAms1, "external", 2);
    approved(
        &r.offer("multicloud", 150, 0)
            .release(target, "kilo")
            .pools(&[external]),
    )
    .rejects(&request, ContractError::Combination);
    let manual = r
        .offer("multicloud", 150, 2)
        .release(target, "kilo")
        .upgrade("1.31.2", false);
    let case = approved(&manual);
    let control = UpgradeCluster::request(CLUSTER, target, false)?;
    let client = case.client::<UpgradeCluster>(&[]);
    let _prepared = client.prepare(&control, case.intent)?;
    Ok(())
}

#[test]
fn pool_provisioning_enforces_peak_and_dependencies() -> Result<()> {
    use pools::{create, plan};
    let shape = KubePool::new(Zone::FrPar1, TYPE, 3);
    let shapes = [shape];
    let base = plan::<CreatePool>().pools(&shapes);
    let simple = || create(CLUSTER, "fr-par-1", TYPE, false, 3, false);
    approved(&base).rejects(
        &create(CLUSTER, "nl-ams-1", TYPE, false, 3, false)?,
        ContractError::Scope,
    );
    approved(&base.offer("kapsule", 150, 148)).rejects(&simple()?, ContractError::Limit);
    approved(&base.offer("kapsule", 501, 0)).rejects(&simple()?, ContractError::Limit);
    let policy = CreatePoolRequestUpgradePolicy::object()?
        .with(CreatePoolRequestUpgradePolicy::MAX_UNAVAILABLE, 1)?
        .with(CreatePoolRequestUpgradePolicy::MAX_SURGE, 1)?;
    let autoscale = || create(CLUSTER, "fr-par-1", TYPE, true, 3, false);
    approved(&base.pools(&[shape.autoscaling(2, 7)]))
        .rejects(&autoscale()?, ContractError::Missing);
    approved(&base.pools(&[shape.autoscaling(4, 7)])).rejects(
        &autoscale()?
            .with(CreatePool::MIN_SIZE, 4)?
            .with(CreatePool::MAX_SIZE, 7)?,
        ContractError::Combination,
    );
    let full = shape.autoscaling(1, 20).placement(id(GROUP)).rollout(1, 1);
    approved(&base.pools(&[full])).rejects(
        &autoscale()?
            .with(CreatePool::MIN_SIZE, 1)?
            .with(CreatePool::MAX_SIZE, 20)?
            .with(CreatePool::PLACEMENT_GROUP_ID, GROUP)?
            .with(CreatePool::UPGRADE_POLICY, &policy)?,
        ContractError::Limit,
    );
    approved(&base.pools(&[shape.private_only()])).rejects(
        &create(CLUSTER, "fr-par-1", TYPE, false, 3, true)?,
        ContractError::Combination,
    );
    approved(&base).rejects(
        &simple()?.with(CreatePool::ROOT_VOLUME_TYPE, "b_ssd")?,
        ContractError::Value,
    );
    approved(&base).rejects(
        &simple()?.with(CreatePool::MAX_TERMINATION_GRACE_PERIOD, "3601s")?,
        ContractError::Value,
    );
    for kind in ["DEV1-S", "PLAY2-PICO", "STARDUST1-S"] {
        approved(&base.pools(&[KubePool::new(Zone::FrPar1, kind, 3)])).rejects(
            &create(CLUSTER, "fr-par-1", kind, false, 3, false)?,
            ContractError::Value,
        );
    }
    let blobs = [("bootstrap", b"fixture".as_slice())];
    approved(&base).rejects(
        &simple()?.with(CreatePool::USER_DATA, &blobs)?,
        ContractError::Intent,
    );
    approved(&base).rejects(
        &simple()?.with(CreatePool::KUBELET_ARGS, &[("max-pods", "60")])?,
        ContractError::Intent,
    );
    Ok(())
}

#[test]
fn cross_region_requires_kosmos_and_external_nodes_cannot_autoheal() -> Result<()> {
    use pools::{create, plan};
    let path = format!("{ROOT}/pools/{POOL}");
    let request = GetPool::request(POOL)?;
    let remote = pool().replace("fr-par-1", "nl-ams-1");
    let r = review::<GetPool>().pool(id(POOL));
    approved(&r).rejects_body(&request, &path, &remote);
    let _ = approved(&r.offer("multicloud", 150, 0)).exchange(
        request,
        Method::Get,
        &path,
        None,
        &remote,
    );
    let kind = "external";
    let shape = KubePool::new(Zone::NlAms1, kind, 0);
    approved(
        &plan::<CreatePool>()
            .offer("multicloud", 150, 0)
            .release("1.31.2", "kilo")
            .pools(&[shape]),
    )
    .rejects(
        &create(CLUSTER, "nl-ams-1", kind, false, 0, false)?,
        ContractError::Combination,
    );
    Ok(())
}

#[test]
fn pool_settings_require_replacement_and_valid_entries() -> Result<()> {
    let labels = review::<SetPoolLabels>().pool(id(POOL)).disruption();
    let bad_labels = SetPoolLabels::request(POOL, &[("Not.DNS/role", "api")])?;
    approved(&labels).rejects(&bad_labels, ContractError::Intent);
    approved(&labels.replace_all()).rejects(&bad_labels, ContractError::Value);
    let taints = review::<SetPoolTaints>()
        .pool(id(POOL))
        .disruption()
        .replace_all();
    let key = CoreV1Taint::object()?.with(CoreV1Taint::KEY, "dedicated")?;
    approved(&taints).rejects(
        &SetPoolTaints::request(POOL, &[&key])?,
        ContractError::Missing,
    );
    let ok_taint = key.with(CoreV1Taint::EFFECT, "NoExecute")?;
    approved(&taints).rejects(
        &SetPoolTaints::request(POOL, &[&ok_taint, &ok_taint])?,
        ContractError::Duplicate,
    );
    let bad = CoreV1Taint::object()?
        .with(CoreV1Taint::KEY, "dedicated")?
        .with(CoreV1Taint::EFFECT, "noexecute")?;
    approved(&taints).rejects(
        &SetPoolTaints::request(POOL, &[&bad])?,
        ContractError::Value,
    );
    Ok(())
}

#[test]
fn pool_replies_check_capacity_identity_and_termination_bounds() -> Result<()> {
    let path = format!("{ROOT}/pools/{POOL}");
    let query = GetPool::request(POOL)?;
    let base = review::<GetPool>().pool(id(POOL));
    let case = approved(&base);
    for value in [
        pool().replace(CLUSTER, NETWORK),
        pool().replace(POOL, NETWORK),
        pool().replace("\"size\":3", "\"size\":501"),
        pool().replace(
            "\"status\"",
            r#""max_termination_grace_period":"3600.01s","status""#,
        ),
        pool().replace(
            "\"status\"",
            r#""upgrade_policy":{"max_surge":498,"max_unavailable":0},"status""#,
        ),
        pool().replace(
            "\"status\"",
            r#""upgrade_policy":{"max_surge":0,"max_unavailable":0},"status""#,
        ),
        pool().replace(
            "\"autoscaling\":false",
            r#""autoscaling":true,"min_size":4,"max_size":6"#,
        ),
    ] {
        case.rejects_body(&query, &path, &value);
    }
    Ok(())
}
