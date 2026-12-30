use super::*;
use crate::control::kafka::v1alpha1::api::*;

#[test]
fn no_unreviewed_brokers_networks_or_disk_costs() -> Result<()> {
    use clusters::{create, private, proposed, volume};
    let details = EndpointSpecPrivateNetworkDetails::object()?
        .with(EndpointSpecPrivateNetworkDetails::PRIVATE_NETWORK_ID, PN)?;
    let attach = private(&details)?;
    let selected = [&attach];
    let disk = volume()?;
    let az = ClusterMultiAZDetailsInput::object()?;
    let password = sample_password(22);
    let make = |n| create(&disk, &selected, &password, n)?.with(CreateCluster::MULTI_AZ, &az);
    let networks = [id(PN)];
    let base = plan(&networks);
    for (n, error) in [
        (0, ContractError::Limit),
        (1, ContractError::Combination),
        (2, ContractError::Value),
        (31, ContractError::Limit),
    ] {
        approved(&proposed(&KafkaPlan { brokers: n, ..base })).rejects(&make(n)?, error);
    }
    let one = KafkaPlan {
        brokers: 1,
        placement: KafkaPlacement::Single(Zone::FrPar1),
        ..base
    };
    let zone =
        ClusterMonoAZDetailsInput::object()?.with(ClusterMonoAZDetailsInput::ZONE, "fr-par-1")?;
    let single = create(&disk, &selected, &password, 1)?.with(CreateCluster::MONO_AZ, &zone)?;
    let r = proposed(&one);
    let case = approved(&r);
    let client = case.client::<CreateCluster>(&[]);
    let _prepared = client.prepare(&single, case.intent)?;
    let foreign = KafkaPlan {
        placement: KafkaPlacement::Single(Zone::NlAms1),
        ..one
    };
    approved(&proposed(&foreign)).rejects(&single, ContractError::Scope);
    approved(&proposed(&base)).rejects(
        &create(&disk, &selected, &password, 3)?,
        ContractError::Missing,
    );
    approved(&proposed(&base)).rejects(
        &make(3)?.with(CreateCluster::MONO_AZ, &zone)?,
        ContractError::Combination,
    );
    let moved = KafkaPlan {
        networks: &[id(OTHER)],
        ..base
    };
    approved(&proposed(&moved)).rejects(&make(3)?, ContractError::Scope);
    let duplicate = KafkaPlan {
        networks: &[id(PN), id(PN)],
        ..base
    };
    approved(&proposed(&duplicate)).rejects(&make(3)?, ContractError::Duplicate);
    let public = EndpointSpecPublicDetails::object()?;
    let spec = EndpointSpec::object()?.with(EndpointSpec::PUBLIC_NETWORK, &public)?;
    let exposure = review::<CreateEndpoint>(StreamAction::Attach {
        cluster: id(CLUSTER),
        network: id(PN),
    });
    approved(&exposure).rejects(
        &CreateEndpoint::request(CLUSTER, &spec)?,
        ContractError::Combination,
    );
    approved(&proposed(&base)).rejects(
        &create(&disk, &[&spec], &password, 3)?.with(CreateCluster::MULTI_AZ, &az)?,
        ContractError::Combination,
    );
    let budget = KafkaPlan {
        storage_budget: 59_999_999_999,
        ..base
    };
    approved(&proposed(&budget)).rejects(&make(3)?, ContractError::Limit);
    let overflow = KafkaPlan {
        volume_bounds: (1, u64::MAX, 1),
        storage_budget: u64::MAX,
        bytes_per_broker: u64::MAX,
        ..base
    };
    approved(&proposed(&overflow)).rejects(&make(3)?, ContractError::Limit);
    for bad in [
        KafkaPlan {
            bytes_per_broker: BYTES + 1,
            ..base
        },
        KafkaPlan {
            volume_bounds: (1, u64::MAX, 0),
            ..base
        },
        KafkaPlan {
            volume_type: "unknown_type",
            ..base
        },
    ] {
        approved(&proposed(&bad)).rejects(&make(3)?, ContractError::Value);
    }
    Ok(())
}

#[test]
fn no_shrink_downgrade_or_missing_patch() -> Result<()> {
    let networks = [id(PN)];
    let base = plan(&networks);
    let response = read(&cluster().replace(VERSION, "4.0.1"))?;
    let observed = response.data()?;
    let action = StreamAction::ChangeKafka {
        cluster: id(CLUSTER),
        observed: &observed,
        plan: &base,
    };
    let r = review::<UpdateCluster>(action);
    approved(&r).rejects(&UpdateCluster::request(CLUSTER)?, ContractError::Missing);
    approved(&r).rejects(
        &UpdateCluster::request(CLUSTER)?.with(UpdateCluster::VERSION, VERSION)?,
        ContractError::Combination,
    );
    for current_bytes in [BYTES, 30_000_000_000] {
        let response = read(&cluster().replace("20000000000", &format!("{current_bytes}")))?;
        let observed = response.data()?;
        let r = review::<UpdateCluster>(StreamAction::ChangeKafka {
            cluster: id(CLUSTER),
            observed: &observed,
            plan: &base,
        });
        approved(&r).rejects(
            &UpdateCluster::request(CLUSTER)?.with(UpdateCluster::VOLUME_SIZE_BYTES, BYTES)?,
            ContractError::Combination,
        );
    }
    Ok(())
}

pub(super) fn read(item: &str) -> Result<ControlResponse<GetCluster>> {
    Ok(
        approved(&review::<GetCluster>(StreamAction::KafkaCluster(id(
            CLUSTER,
        ))))
        .exchange(
            GetCluster::request(CLUSTER)?,
            Method::Get,
            &format!("{K}/clusters/{CLUSTER}"),
            None,
            item,
        ),
    )
}

#[test]
fn patch_requires_ready_observation_and_unchanged_placement() -> Result<()> {
    let networks = [id(PN)];
    let plan = plan(&networks);
    let change = UpdateCluster::request(CLUSTER)?.with(UpdateCluster::NAME, "new")?;
    for (status, state) in [
        ("creating", KafkaState::Pending),
        ("locked", KafkaState::Intervention),
        ("deleted_future", KafkaState::Unknown),
        ("error", KafkaState::Failed),
        ("deleting", KafkaState::Deleting),
    ] {
        let response = read(&cluster().replace("ready", status))?;
        let observed = response.data()?;
        assert_eq!(KafkaState::cluster(&observed)?, state);
        let r = review::<UpdateCluster>(StreamAction::ChangeKafka {
            cluster: id(CLUSTER),
            observed: &observed,
            plan: &plan,
        });
        approved(&r).rejects(&change, ContractError::Intent);
    }
    for changed in [
        cluster().replace(PN, OTHER),
        cluster().replace(NODE, "KAFKA-PRO"),
        cluster().replace("\"node_amount\":3", "\"node_amount\":6"),
        cluster().replace(r#""multi_az":{}"#, r#""mono_az":{"zone":"fr-par-1"}"#),
    ] {
        let response = read(&changed)?;
        let observed = response.data()?;
        let r = review::<UpdateCluster>(StreamAction::ChangeKafka {
            cluster: id(CLUSTER),
            observed: &observed,
            plan: &plan,
        });
        approved(&r).rejects(&change, ContractError::Scope);
    }
    Ok(())
}

#[test]
fn reject_foreign_networks_invalid_settings_and_bad_ports() -> Result<()> {
    let path = format!("{K}/clusters/{CLUSTER}");
    let query = GetCluster::request(CLUSTER)?;
    let r = review::<GetCluster>(StreamAction::KafkaCluster(id(CLUSTER)));
    let item = cluster();
    for bad in [
        item.replace(ORG, OTHER),
        item.replace(PROJECT, OTHER),
        item.replace(CLUSTER, OTHER),
        item.replace("fr-par", "nl-ams"),
        item.replace("/endpoints/", "/clusters/"),
        item.replace("9093", "0"),
        item.replace("9093", "70000"),
        item.replace("broker-1.kafka.fr-par.scw.cloud", "example.net"),
        item.replace(".scw.cloud", ".scw.cloud.invalid"),
        item.replace("kafka.fr-par.scw", "kafka.nl-ams.scw"),
        item.replace("broker-1.", "user@broker-1."),
        item.replace("\"node_amount\":3", "\"node_amount\":1"),
        item.replace(
            "\"int_value\":1000",
            r#""bool_value":false,"int_value":1000"#,
        ),
        item.replace(
            "\"private_network\"",
            r#""public_network":{},"private_network""#,
        ),
        item.replace("20000000000", "18446744073709551615"),
    ] {
        approved(&r).rejects_body(&query, &path, &bad);
    }
    Ok(())
}

#[test]
fn no_cross_operation_product_or_project_authority() -> Result<()> {
    let choice = StreamAction::KafkaCluster(id(CLUSTER));
    let r = review::<GetCluster>(choice);
    let request = GetCluster::request(CLUSTER)?;
    cx().rejects(&request, ContractError::Intent);
    approved(&r).rejects(&GetCluster::request(OTHER)?, ContractError::Scope);
    approved(&r).rejects(&DeleteCluster::request(CLUSTER)?, ContractError::Intent);
    Case {
        intent: approved(&r).intent.accept_contract(),
        ..cx()
    }
    .rejects(&request, ContractError::Intent);
    Case {
        intent: Intent::default().streams(&r),
        ..cx()
    }
    .rejects(&request, ContractError::Intent);
    approved(&StreamReview::new::<GetCluster>(
        org(),
        Region::FrPar,
        choice,
    ))
    .rejects(&request, ContractError::Scope);
    approved(&StreamReview::new::<GetCluster>(
        project(),
        Region::NlAms,
        choice,
    ))
    .rejects(&request, ContractError::Scope);
    let inventory = review::<ListClusters>(StreamAction::Inventory);
    let case = approved(&inventory);
    case.rejects(&ListClusters::request()?, ContractError::Scope);
    case.rejects(
        &ListClusters::request()?.with(ListClusters::PROJECT_ID, ORG)?,
        ContractError::Scope,
    );
    case.rejects(
        &ListClusters::request()?
            .with(ListClusters::PROJECT_ID, PROJECT)?
            .with(ListClusters::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    Ok(())
}
