use super::*;

#[test]
fn static_private_endpoint_migration_and_removal() -> Result<()> {
    let network = EndpointSpecPrivateNetwork::object()?
        .with(EndpointSpecPrivateNetwork::PRIVATE_NETWORK_ID, NETWORK)?
        .with(EndpointSpecPrivateNetwork::SERVICE_IP, "10.1.0.2/24")?;
    let spec = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &network)?;
    let attach = || CreateEndpoint::request(DB, &spec);
    write(
        &review(&attach()?, RdbChange::Attach).network_change(),
        attach()?,
        Method::Post,
        &format!("instances/{DB}/endpoints"),
        Some(&format!(
            r#"{{"endpoint_spec":{{"private_network":{{"private_network_id":"{NETWORK}","service_ip":"10.1.0.2/24"}}}}}}"#
        )),
        &endpoint(),
    );
    let path = format!("endpoints/{ENDPOINT}");
    let target = RdbEvidence::Endpoint {
        endpoint: id(ENDPOINT),
        source: id(DB),
        destination: Some(id(OTHER)),
    };
    let migrate = || MigrateEndpoint::request(ENDPOINT, OTHER);
    write(
        &review(&migrate()?, RdbChange::Migrate)
            .network_change()
            .interruption()
            .evidence(target),
        migrate()?,
        Method::Post,
        &format!("{path}/migrate"),
        Some(&format!(r#"{{"instance_id":"{OTHER}"}}"#)),
        &endpoint(),
    );
    let attached = RdbEvidence::Endpoint {
        endpoint: id(ENDPOINT),
        source: id(OTHER),
        destination: None,
    };
    let delete = || DeleteEndpoint::request(ENDPOINT);
    write(
        &review(&delete()?, RdbChange::Detach)
            .network_change()
            .interruption()
            .evidence(attached),
        delete()?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn create_replica_with_direct_access_then_attach_ipam() -> Result<()> {
    let direct = ReadReplicaEndpointSpecDirectAccess::object()?;
    let public =
        ReadReplicaEndpointSpec::object()?.with(ReadReplicaEndpointSpec::DIRECT_ACCESS, &direct)?;
    let specs = [&public];
    let create = || {
        CreateReadReplica::request(DB)?
            .with(CreateReadReplica::ENDPOINT_SPEC, &specs)?
            .with(CreateReadReplica::SAME_ZONE, false)
    };
    write(
        &review(&create()?, RdbChange::Provision)
            .network_change()
            .evidence(RdbEvidence::ReplicaCount(id(DB), 2)),
        create()?,
        Method::Post,
        "read-replicas",
        Some(&format!(
            r#"{{"instance_id":"{DB}","endpoint_spec":[{{"direct_access":{{}}}}],"same_zone":false}}"#
        )),
        &replica().replace(r#""status":"#, r#""same_zone":false,"status":"#),
    );
    let ipam = ReadReplicaEndpointSpecPrivateNetworkIpamConfig::object()?;
    let network = ReadReplicaEndpointSpecPrivateNetwork::object()?
        .with(
            ReadReplicaEndpointSpecPrivateNetwork::PRIVATE_NETWORK_ID,
            NETWORK,
        )?
        .with(ReadReplicaEndpointSpecPrivateNetwork::IPAM_CONFIG, &ipam)?;
    let private = ReadReplicaEndpointSpec::object()?
        .with(ReadReplicaEndpointSpec::PRIVATE_NETWORK, &network)?;
    let specs = [&private];
    let attach = || CreateReadReplicaEndpoint::request(REPLICA, &specs);
    let additional = endpoint()
        .replace(ENDPOINT, OTHER_ENDPOINT)
        .replace("static", "ipam");
    write(
        &review(&attach()?, RdbChange::Attach)
            .network_change()
            .evidence(replica_state()),
        attach()?,
        Method::Post,
        &format!("read-replicas/{REPLICA}/endpoints"),
        Some(&format!(
            r#"{{"endpoint_spec":[{{"private_network":{{"private_network_id":"{NETWORK}","ipam_config":{{}}}}}}]}}"#
        )),
        &replica().replace("]}", &format!(",{additional}]}}")),
    );
    Ok(())
}

#[test]
fn reset_preserves_endpoints_promotion_returns_instance_delete_returns_replica() -> Result<()> {
    let path = format!("read-replicas/{REPLICA}");
    let reset = || ResetReadReplica::request(REPLICA);
    write(
        &review(&reset()?, RdbChange::Reset)
            .evidence(replica_state())
            .retention(time(END), None)
            .interruption(),
        reset()?,
        Method::Post,
        &format!("{path}/reset"),
        Some("{}"),
        &replica().replace("ready", "initializing"),
    );
    let promote = || PromoteReadReplica::request(REPLICA);
    write(
        &review(&promote()?, RdbChange::Promote)
            .evidence(replica_state())
            .privileges()
            .interruption()
            .network_change(),
        promote()?,
        Method::Post,
        &format!("{path}/promote"),
        Some("{}"),
        &instance().replace(DB, OTHER),
    );
    let delete = || DeleteReadReplica::request(REPLICA);
    write(
        &review(&delete()?, RdbChange::Delete)
            .evidence(replica_state())
            .interruption()
            .network_change()
            .retention(time(END), None),
        delete()?,
        Method::Delete,
        &path,
        None,
        &replica().replace("ready", "deleting"),
    );
    Ok(())
}

#[test]
fn no_implicit_replica_slot_or_network_fallback() -> Result<()> {
    let create = CreateReadReplica::request(DB)?;
    let proof = review(&create, RdbChange::Provision).network_change();
    approved(&proof.evidence(RdbEvidence::ReplicaCount(id(DB), 3)))
        .rejects(&create, ContractError::Limit);
    approved(&proof.evidence(RdbEvidence::ReplicaCount(id(OTHER), 0)))
        .rejects(&create, ContractError::Scope);
    let direct = ReadReplicaEndpointSpecDirectAccess::object()?;
    let public =
        ReadReplicaEndpointSpec::object()?.with(ReadReplicaEndpointSpec::DIRECT_ACCESS, &direct)?;
    let items = [&public];
    let request = CreateReadReplicaEndpoint::request(REPLICA, &items)?;
    approved(
        &review(&request, RdbChange::Attach)
            .network_change()
            .evidence(replica_state()),
    )
    .rejects(&request, ContractError::Duplicate);
    let req = MigrateEndpoint::request(ENDPOINT, DB)?;
    let proof = review(&req, RdbChange::Migrate)
        .network_change()
        .interruption()
        .evidence(RdbEvidence::Endpoint {
            endpoint: id(ENDPOINT),
            source: id(DB),
            destination: Some(id(OTHER)),
        });
    approved(&proof).rejects(&req, ContractError::Scope);
    Ok(())
}

#[test]
fn nested_network_swaps_and_returned_network_drift_fail() -> Result<()> {
    let network = |uuid| {
        EndpointSpecPrivateNetwork::object()?
            .with(EndpointSpecPrivateNetwork::PRIVATE_NETWORK_ID, uuid)?
            .with(EndpointSpecPrivateNetwork::SERVICE_IP, "10.1.0.2/24")
    };
    let expected = network(NETWORK)?;
    let changed = network(OTHER)?;
    let first = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &expected)?;
    let second = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &changed)?;
    let request = CreateEndpoint::request(DB, &first)?;
    let proof = review(&request, RdbChange::Attach).network_change();
    approved(&proof).rejects(
        &CreateEndpoint::request(DB, &second)?,
        ContractError::Intent,
    );
    for invalid in [
        endpoint().replace(NETWORK, OTHER),
        endpoint().replace("static", "ipam"),
        endpoint().replace("10.1.0.2", "10.1.0.3"),
    ] {
        delivery::rejected(&request, &proof, &invalid)?;
    }
    let network = EndpointSpecPrivateNetwork::object()?
        .with(EndpointSpecPrivateNetwork::PRIVATE_NETWORK_ID, NETWORK)?
        .with(EndpointSpecPrivateNetwork::SERVICE_IP, "127.0.0.1/32")?;
    let spec = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &network)?;
    let req = CreateEndpoint::request(DB, &spec)?;
    approved(&review(&req, RdbChange::Attach).network_change()).rejects(&req, ContractError::Value);
    Ok(())
}
