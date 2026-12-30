use super::*;
use crate::control::kafka::v1alpha1::api::*;

pub(super) fn proposed<'a>(plan: &'a KafkaPlan<'a>) -> StreamReview<'a> {
    review::<CreateCluster>(StreamAction::CreateKafka {
        name: "orders",
        user: USER,
        plan,
    })
}

pub(super) fn private<'a>(
    details: &'a Record<'a, EndpointSpecPrivateNetworkDetails>,
) -> Result<Record<'a, EndpointSpec>> {
    EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, details)
}

pub(super) fn create<'a>(
    volume: &'a Record<'a, CreateClusterRequestVolumeSpec>,
    networks: &'a [&'a Record<'a, EndpointSpec>],
    password: &'a str,
    nodes: u32,
) -> Result<Record<'a, CreateCluster>> {
    CreateCluster::request(CreateClusterFields {
        project_id: PROJECT,
        name: "orders",
        version: VERSION,
        node_amount: nodes,
        node_type: NODE,
        volume,
        endpoints: networks,
        user_name: USER,
        password,
    })
}

pub(super) fn volume() -> Result<Record<'static, CreateClusterRequestVolumeSpec>> {
    CreateClusterRequestVolumeSpec::object()?
        .with(CreateClusterRequestVolumeSpec::SIZE_BYTES, BYTES)?
        .with(CreateClusterRequestVolumeSpec::TYPE_, "sbs_5k")
}

#[test]
fn provision_with_reviewed_private_network_and_compare_rollout() -> Result<()> {
    let details = EndpointSpecPrivateNetworkDetails::object()?
        .with(EndpointSpecPrivateNetworkDetails::PRIVATE_NETWORK_ID, PN)?;
    let attach = private(&details)?;
    let disk = volume()?;
    let az = ClusterMultiAZDetailsInput::object()?;
    let selected = [&attach];
    let password = sample_password(22);
    let request = create(&disk, &selected, &password, 3)?
        .with(CreateCluster::MULTI_AZ, &az)?
        .with(CreateCluster::TAGS, &["env=dev", "test"])?;
    assert_eq!(format!("{request:?}"), "Record([redacted])");
    let networks = [id(PN)];
    let plan = plan(&networks);
    assert_eq!(plan.total_bytes()?, 60_000_000_000);
    let body = format!(
        concat!(
            r#"{{"project_id":"{}","name":"orders","version":"4.0.0","tags":["env=dev","test"],"node_amount":3,"node_type":"KAFKA-DEV-S","#,
            r#""volume":{{"size_bytes":20000000000,"type":"sbs_5k"}},"endpoints":[{{"private_network":{{"private_network_id":"{}"}}}}],"#,
            r#""user_name":"ingest.worker","password":"{}","multi_az":{{}}}}"#
        ),
        PROJECT, PN, password
    );
    let response = approved(&proposed(&plan)).exchange(
        request,
        Method::Post,
        &format!("{K}/clusters"),
        Some(&body),
        &cluster().replace("ready", "creating"),
    );
    let project = ok(ProjectId::new(PROJECT));
    assert_eq!(
        KafkaState::rollout(project, id(CLUSTER), &plan, &response.data()?)?,
        KafkaState::Pending
    );
    let r = review::<GetCluster>(StreamAction::KafkaCluster(id(CLUSTER)));
    let item = approved(&r).exchange(
        GetCluster::request(CLUSTER)?,
        Method::Get,
        &format!("{K}/clusters/{CLUSTER}"),
        None,
        &cluster(),
    );
    let observe = |cluster, desired: &KafkaPlan<'_>| {
        KafkaState::rollout(project, cluster, desired, &item.data()?)
    };
    assert_eq!(observe(id(CLUSTER), &plan)?, KafkaState::Ready);
    assert_eq!(observe(id(OTHER), &plan), Err(ContractError::Scope));
    let stale = KafkaPlan {
        version: "4.0.1",
        ..plan
    };
    assert_eq!(observe(id(CLUSTER), &stale)?, KafkaState::Pending);
    let moved = KafkaPlan {
        networks: &[id(OTHER)],
        ..plan
    };
    assert_eq!(observe(id(CLUSTER), &moved), Err(ContractError::Scope));
    Ok(())
}

#[test]
fn filter_change_and_destroy() -> Result<()> {
    let path = format!("{K}/clusters");
    let list = ListClusters::request()?
        .with(ListClusters::PROJECT_ID, PROJECT)?
        .with(ListClusters::NAME, "ord")?
        .with(ListClusters::TAGS, &["env=dev", "test"])?
        .with(ListClusters::PAGE, 1)?
        .with(ListClusters::PAGE_SIZE, 5)?;
    let filter =
        format!("tags=env%3Ddev&tags=test&name=ord&project_id={PROJECT}&page=1&page_size=5");
    let result = approved(&review::<ListClusters>(StreamAction::Inventory)).exchange(
        list,
        Method::Get,
        &format!("{path}?{filter}"),
        None,
        &page("clusters", &cluster()),
    );
    assert_eq!(result.page().map(Page::count), Some(1));
    let path = format!("{path}/{CLUSTER}");
    let networks = [id(PN)];
    let plan = KafkaPlan {
        version: "4.0.1",
        bytes_per_broker: 30_000_000_000,
        ..plan(&networks)
    };
    let rows = result
        .data()?
        .get(ListClustersResponse::CLUSTERS)?
        .required()?;
    let observed = rows.iter().next().ok_or(ContractError::Missing)??;
    let change = StreamAction::ChangeKafka {
        cluster: id(CLUSTER),
        observed: &observed,
        plan: &plan,
    };
    let update = UpdateCluster::request(CLUSTER)?
        .with(UpdateCluster::VERSION, "4.0.1")?
        .with(UpdateCluster::VOLUME_SIZE_BYTES, 30_000_000_000)?;
    let result = approved(&review::<UpdateCluster>(change)).exchange(
        update,
        Method::Patch,
        &path,
        Some(r#"{"version":"4.0.1","volume_size_bytes":30000000000}"#),
        &cluster().replace("ready", "upgrading"),
    );
    assert_eq!(KafkaState::cluster(&result.data()?)?, KafkaState::Pending);
    let result = approved(&review::<DeleteCluster>(StreamAction::DestroyKafka(id(
        CLUSTER,
    ))))
    .exchange(
        DeleteCluster::request(CLUSTER)?,
        Method::Delete,
        &path,
        None,
        &cluster().replace("ready", "deleting"),
    );
    assert_eq!(KafkaState::cluster(&result.data()?)?, KafkaState::Deleting);
    Ok(())
}

#[test]
fn provision_and_remove_endpoint() -> Result<()> {
    let details = EndpointSpecPrivateNetworkDetails::object()?
        .with(EndpointSpecPrivateNetworkDetails::PRIVATE_NETWORK_ID, PN)?;
    let spec = private(&details)?;
    let r = review::<CreateEndpoint>(StreamAction::Attach {
        cluster: id(CLUSTER),
        network: id(PN),
    });
    let body = format!(
        r#"{{"cluster_id":"{CLUSTER}","endpoint":{{"private_network":{{"private_network_id":"{PN}"}}}}}}"#
    );
    let _ = approved(&r).exchange(
        CreateEndpoint::request(CLUSTER, &spec)?,
        Method::Post,
        &format!("{K}/endpoints"),
        Some(&body),
        &endpoint(),
    );
    let current = checks::read(&cluster())?;
    let observed = current.data()?;
    let del = |cluster, endpoint, disconnect| {
        review::<DeleteEndpoint>(StreamAction::Detach {
            cluster: id(cluster),
            endpoint: id(endpoint),
            observed: &observed,
            disconnect,
        })
    };
    approved(&del(OTHER, ENDPOINT, true))
        .rejects(&DeleteEndpoint::request(ENDPOINT)?, ContractError::Scope);
    approved(&del(CLUSTER, OTHER, true))
        .rejects(&DeleteEndpoint::request(OTHER)?, ContractError::Scope);
    approved(&del(CLUSTER, ENDPOINT, false))
        .rejects(&DeleteEndpoint::request(ENDPOINT)?, ContractError::Intent);
    let _ = approved(&del(CLUSTER, ENDPOINT, true)).exchange(
        DeleteEndpoint::request(ENDPOINT)?,
        Method::Delete,
        &format!("{K}/endpoints/{ENDPOINT}"),
        None,
        "",
    );
    Ok(())
}
