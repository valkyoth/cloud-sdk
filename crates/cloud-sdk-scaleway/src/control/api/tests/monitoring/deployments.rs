use super::*;
use crate::wire::scalar::Timestamp;
use d::*;

pub(super) fn endpoint() -> String {
    format!(
        r#"{{"id":"{ENDPOINT}","region":"fr-par","private_network":{{"private_network_id":"{PN}"}},"services":[{{"name":"grafana","port":443,"url":"https://viz.example.test"}}],"srn":"srn://dataviz.scw.eu/regions/fr-par/endpoints/{ENDPOINT}"}}"#
    )
}

pub(super) fn deployment() -> String {
    format!(
        r#"{{"id":"{DV}","organization_id":"{ORG}","project_id":"{PROJECT}","name":"orders","tags":["ops"],"status":"ready","node_type":"DV-S","node_count":2,"version":"12.1","region":"fr-par","volume":{{"type":"sbs_5k","size_bytes":"20000000000"}},"endpoints":[{}],"srn":"srn://dataviz.scw.eu/regions/fr-par/deployments/{DV}"}}"#,
        endpoint()
    )
}

pub(super) fn current() -> Result<ControlResponse<GetDeployment>> {
    Ok(
        alpha(&review::<GetDeployment>(Action::Get(id(DV)))).exchange(
            GetDeployment::request(DV)?,
            Method::Get,
            &format!("{D}/deployments/{DV}"),
            None,
            &deployment(),
        ),
    )
}

fn types() -> Result<ControlResponse<ListNodeTypes>> {
    let node = r#"{"name":"DV-S","stock_status":"available","description":"small","vcpus":2,"memory_bytes":"4000000000","disabled":false,"beta":false,"instance_range":"DV","available_volume_types":[{"type":"sbs_5k","min_size_bytes":"10000000000","max_size_bytes":"100000000000","chunk_size_bytes":"1000000000"}],"region":"fr-par","srn":"srn://dataviz.scw.eu/regions/fr-par/node-types/DV-S"}"#;
    Ok(alpha(&review::<ListNodeTypes>(Action::Inspect)).exchange(
        ListNodeTypes::request()?
            .with(ListNodeTypes::ORDER_BY, "vcpus_asc")?
            .with(ListNodeTypes::PAGE, 1)?,
        Method::Get,
        &format!("{D}/node-types?order_by=vcpus_asc&page=1"),
        None,
        &page("node_types", node),
    ))
}

#[test]
fn deployment_requires_an_observed_offer_version_volume_and_exposure() -> Result<()> {
    let request = ListVersions::request()?
        .with(ListVersions::PAGE_SIZE, 2)?
        .with(ListVersions::VERSION, "12.1")?;
    let inspect = review::<ListVersions>(Action::Inspect);
    cx(&inspect).rejects(&request, ContractError::Intent);
    let versions=alpha(&inspect).exchange(request,Method::Get,&format!("{D}/versions?page_size=2&version=12.1"),None,
        &page("versions",r#"{"version":"12.1","region":"fr-par","beta":false,"disabled":false,"end_of_life":"2028-01-01T00:00:00Z","srn":"srn://dataviz.scw.eu/regions/fr-par/versions/12.1"}"#));
    let choice = versions
        .data()?
        .get(ListVersionsResponse::VERSIONS)?
        .required()?;
    let version = choice.iter().next().ok_or(ContractError::Missing)??;
    let offers = types()?;
    let nodes = offers
        .data()?
        .get(ListNodeTypesResponse::NODE_TYPES)?
        .required()?;
    let node = nodes.iter().next().ok_or(ContractError::Missing)??;
    let private = InputEndpointSpecPrivateNetworkDetails::object(PN)?;
    let spec = InputEndpointSpec::object()?.with(InputEndpointSpec::PRIVATE_NETWORK, &private)?;
    let endpoints = [&spec];
    let volume = InputVolume::object("sbs_5k", 20_000_000_000)?;
    let request =
        CreateDeployment::request(PROJECT, "orders", &["ops"], 2, "DV-S", &endpoints, "12.1")?
            .with(CreateDeployment::USER_NAME, "team")?
            .with(CreateDeployment::PASSWORD, "fixture-passphrase")?
            .with(CreateDeployment::VOLUME, &volume)?;
    let exposures = [Exposure::Private(id(PN))];
    let plan = DeploymentPlan {
        name: "orders",
        tags: &["ops"],
        count: 2,
        node: &node,
        version: &version,
        now: Timestamp::parse("2026-12-01T00:00:00Z")?,
        beta: false,
        volume: Some(("sbs_5k", 20_000_000_000)),
        endpoints: &exposures,
        user: Some("team"),
    };
    let expired = DeploymentPlan {
        now: Timestamp::parse("2028-01-01T00:00:00Z")?,
        ..plan
    };
    alpha(&review::<CreateDeployment>(Action::Deploy(&expired)))
        .rejects(&request, ContractError::Intent);
    let public = DeploymentPlan {
        endpoints: &[Exposure::Public],
        ..plan
    };
    alpha(&review::<CreateDeployment>(Action::Deploy(&public)))
        .rejects(&request, ContractError::Intent);
    let _=alpha(&review::<CreateDeployment>(Action::Deploy(&plan))).exchange(request,Method::Post,&format!("{D}/deployments"),
        Some(&format!(r#"{{"project_id":"{PROJECT}","name":"orders","tags":["ops"],"node_count":2,"node_type":"DV-S","user_name":"team","password":"fixture-passphrase","volume":{{"type":"sbs_5k","size_bytes":20000000000}},"endpoints":[{{"private_network":{{"private_network_id":"{PN}"}}}}],"version":"12.1"}}"#)),&deployment());
    Ok(())
}

#[test]
fn inventory_metadata_and_delete_never_reuse_the_same_approval() -> Result<()> {
    let path = format!("{D}/deployments/{DV}");
    let list = review::<ListDeployments>(Action::Inspect);
    alpha(&list).rejects(&ListDeployments::request()?, ContractError::Missing);
    let response = alpha(&list).exchange(
        ListDeployments::request()?
            .with(ListDeployments::ORGANIZATION_ID, ORG)?
            .with(ListDeployments::PROJECT_ID, PROJECT)?
            .with(ListDeployments::PAGE, 1)?
            .with(ListDeployments::TAGS, &["ops"])?
            .with(ListDeployments::NAME, "ord")?,
        Method::Get,
        &format!(
            "{D}/deployments?organization_id={ORG}&project_id={PROJECT}&page=1&tags=ops&name=ord"
        ),
        None,
        &page("deployments", &deployment()),
    );
    assert_eq!(response.page().and_then(Page::total), Some(1));
    let result = current()?;
    let old = result.data()?;
    let review = review::<UpdateDeployment>(Action::Deployment(
        &old,
        Change::Metadata(Some("new"), Some(&[])),
    ));
    let _ = alpha(&review).exchange(
        UpdateDeployment::request(DV)?
            .with(UpdateDeployment::NAME, "new")?
            .with(UpdateDeployment::TAGS, &[])?,
        Method::Patch,
        &path,
        Some(r#"{"name":"new","tags":[]}"#),
        &deployment()
            .replace("orders", "new")
            .replace(r#"["ops"]"#, "[]"),
    );
    alpha(&review).rejects(&DeleteDeployment::request(DV)?, ContractError::Intent);
    let _ = alpha(&super::review::<DeleteDeployment>(Action::Deployment(
        &old,
        Change::Destroy,
    )))
    .exchange(
        DeleteDeployment::request(DV)?,
        Method::Delete,
        &path,
        None,
        &deployment().replace("ready", "deleting"),
    );
    Ok(())
}

#[test]
fn node_changes_and_aligned_growth_are_disjoint() -> Result<()> {
    let response = current()?;
    let old = response.data()?;
    let grow = format!("{D}/deployments/{DV}/upgrade");
    let scale = review::<UpgradeDeployment>(Action::Deployment(&old, Change::Nodes(3)));
    alpha(&scale).rejects(
        &UpgradeDeployment::request(DV)?
            .with(UpgradeDeployment::NODE_COUNT, 3)?
            .with(UpgradeDeployment::VOLUME_SIZE_BYTES, 25_000_000_000)?,
        ContractError::Combination,
    );
    let _ = alpha(&scale).exchange(
        UpgradeDeployment::request(DV)?.with(UpgradeDeployment::NODE_COUNT, 3)?,
        Method::Post,
        &grow,
        Some(r#"{"node_count":3}"#),
        &deployment().replace("ready", "upgrading"),
    );
    let offers = types()?;
    let nodes = offers
        .data()?
        .get(ListNodeTypesResponse::NODE_TYPES)?
        .required()?;
    let node = nodes.iter().next().ok_or(ContractError::Missing)??;
    for (n, error) in [
        (25_000_000_001, ContractError::Value),
        (20_000_000_000, ContractError::Intent),
    ] {
        alpha(&review::<UpgradeDeployment>(Action::Deployment(
            &old,
            Change::Grow(n, &node),
        )))
        .rejects(
            &UpgradeDeployment::request(DV)?.with(UpgradeDeployment::VOLUME_SIZE_BYTES, n)?,
            error,
        );
    }
    let _ = alpha(&review::<UpgradeDeployment>(Action::Deployment(
        &old,
        Change::Grow(25_000_000_000, &node),
    )))
    .exchange(
        UpgradeDeployment::request(DV)?
            .with(UpgradeDeployment::VOLUME_SIZE_BYTES, 25_000_000_000)?,
        Method::Post,
        &grow,
        Some(r#"{"volume_size_bytes":25000000000}"#),
        &deployment().replace("20000000000", "25000000000"),
    );
    Ok(())
}
