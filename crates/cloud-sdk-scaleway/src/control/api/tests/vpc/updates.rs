use super::*;

#[test]
fn vpc_changes_bind_routing_and_legacy_transitions() -> Result<()> {
    let path = format!("{V}/vpcs/{VPC_ID}");
    let create = || CreateVPC::request("lab", PROJECT)?.with(CreateVPC::ENABLE_ROUTING, true);
    let _ = approve(VpcChange::CreateVpc(&create()?)).exchange(
        create()?,
        Method::Post,
        &format!("{V}/vpcs"),
        Some(&format!(
            r#"{{"name":"lab","project_id":"{PROJECT}","enable_routing":true}}"#
        )),
        &vpc(),
    );
    let update = || UpdateVPC::request(VPC_ID)?.with(UpdateVPC::TAGS, &["a&b"]);
    let _ = approve(VpcChange::UpdateVpc(&update()?)).exchange(
        update()?,
        Method::Patch,
        &path,
        Some(r#"{"tags":["a&b"]}"#),
        &vpc(),
    );
    let disabled = observed_vpc(&vpc().replace("true", "false"))?;
    let _ = approve(VpcChange::EnableRouting(
        &EnableRouting::request(VPC_ID)?,
        &disabled,
    ))
    .exchange(
        EnableRouting::request(VPC_ID)?,
        Method::Post,
        &format!("{path}/enable-routing"),
        Some("{}"),
        &vpc(),
    );
    let before = vpc().replace(
        r#""tags""#,
        r#""custom_routes_propagation_enabled":false,"tags""#,
    );
    let legacy = observed_vpc(&before)?;
    let req = EnableCustomRoutesPropagation::request(VPC_ID)?;
    let case = approve(VpcChange::EnableCustomRoutesPropagation(&req, &legacy));
    case.rejects(&req, ContractError::Intent);
    let _ = Case {
        intent: case.intent.experimental(),
        ..case
    }
    .exchange(
        EnableCustomRoutesPropagation::request(VPC_ID)?,
        Method::Post,
        &format!("{path}/enable-custom-routes-propagation"),
        Some("{}"),
        &before.replace(
            r#""custom_routes_propagation_enabled":false"#,
            r#""custom_routes_propagation_enabled":true"#,
        ),
    );
    let empty = observed_vpc(&vpc().replace(r#""tags""#, r#""private_network_count":0,"tags""#))?;
    let _ = approve(VpcChange::DeleteVpc(
        &DeleteVPC::request(VPC_ID)?,
        &empty,
        false,
    ))
    .exchange(DeleteVPC::request(VPC_ID)?, Method::Delete, &path, None, "");
    Ok(())
}

#[test]
fn network_prefix_dhcp_and_propagation_are_distinct_decisions() -> Result<()> {
    let path = format!("{V}/private-networks/{PN}");
    let create = || {
        CreatePrivateNetwork::request("lan", PROJECT)?
            .with(CreatePrivateNetwork::VPC_ID, VPC_ID)?
            .with(CreatePrivateNetwork::SUBNETS, &["10.0.0.0/24"])
    };
    let _ = approve(VpcChange::CreatePrivateNetwork(&create()?)).exchange(create()?, Method::Post,&format!("{V}/private-networks"),
        Some(&format!(r#"{{"name":"lan","project_id":"{PROJECT}","subnets":["10.0.0.0/24"],"vpc_id":"{VPC_ID}"}}"#)), &network());
    let old = observed_network(&network().replace("true", "false"))?;
    let _ = approve(VpcChange::EnableDhcp(&EnableDHCP::request(PN)?, &old)).exchange(
        EnableDHCP::request(PN)?,
        Method::Post,
        &format!("{path}/enable-dhcp"),
        Some("{}"),
        &network(),
    );
    let update = || {
        UpdatePrivateNetwork::request(PN)?.with(
            UpdatePrivateNetwork::DEFAULT_ROUTE_PROPAGATION_ENABLED,
            false,
        )
    };
    let _ = approve(VpcChange::UpdatePrivateNetwork(&update()?)).exchange(
        update()?,
        Method::Patch,
        &path,
        Some(r#"{"default_route_propagation_enabled":false}"#),
        &network().replace(
            r#""subnets""#,
            r#""default_route_propagation_enabled":false,"subnets""#,
        ),
    );
    let _ = approve(VpcChange::DeletePrivateNetwork(
        &DeletePrivateNetwork::request(PN)?,
    ))
    .exchange(
        DeletePrivateNetwork::request(PN)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn peering_requires_billable_plan_and_exact_distinct_target() -> Result<()> {
    let path = format!("{V}/vpc-connectors/{CONNECTOR}");
    let create = || CreateVPCConnector::request("link", VPC_ID, PEER);
    let req = create()?;
    let case = approve(VpcChange::CreateConnector(&req));
    let client = case.client::<CreateVPCConnector>(&[]);
    let prepared = client.prepare(&req, case.intent)?;
    let mut storage = PlanStorage::new();
    assert!(
        prepared
            .review(decision(Risk::Mutation), &mut storage)
            .is_err()
    );
    let _ = case.exchange(
        create()?,
        Method::Post,
        &format!("{V}/vpc-connectors"),
        Some(&format!(
            r#"{{"name":"link","vpc_id":"{VPC_ID}","target_vpc_id":"{PEER}"}}"#
        )),
        &connector(),
    );
    let update = || UpdateVPCConnector::request(CONNECTOR)?.with(UpdateVPCConnector::NAME, "link");
    let _ = approve(VpcChange::UpdateConnector(&update()?)).exchange(
        update()?,
        Method::Patch,
        &path,
        Some(r#"{"name":"link"}"#),
        &connector(),
    );
    let _ = approve(VpcChange::DeleteConnector(&DeleteVPCConnector::request(
        CONNECTOR,
    )?))
    .exchange(
        DeleteVPCConnector::request(CONNECTOR)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn object_storage_access_keeps_add_replace_clear_and_revoke_distinct() -> Result<()> {
    let path = format!("{V}/object-storage-private-access/{VPC_ID}");
    let networks = format!("{path}/private-networks");
    let enable = || EnableObjectStoragePrivateAccess::request(VPC_ID, &[PN]);
    let data = vpc().replace(
        r#""tags""#,
        r#""object_storage_private_access_enabled":true,"tags""#,
    );
    let _ = approve(VpcChange::EnableAccess(&enable()?)).exchange(
        enable()?,
        Method::Post,
        &format!("{path}/enable"),
        Some(&format!(r#"{{"private_network_ids":["{PN}"]}}"#)),
        &data,
    );
    let add = || AddPrivateNetworkObjectStoragePrivateAccess::request(VPC_ID, PEER);
    let _ = approve(VpcChange::AddAccess(&add()?)).exchange(
        add()?,
        Method::Post,
        &networks,
        Some(&format!(r#"{{"private_network_id":"{PEER}"}}"#)),
        &format!(r#"{{"vpc_id":"{VPC_ID}","private_network_ids":["{PN}","{PEER}"]}}"#),
    );
    let remove = || DeletePrivateNetworkObjectStoragePrivateAccess::request(VPC_ID, PN);
    let _ = approve(VpcChange::RemoveAccess(&remove()?)).exchange(
        remove()?,
        Method::Delete,
        &format!("{networks}/{PN}"),
        None,
        "",
    );
    let clear = || SetPrivateNetworksObjectStoragePrivateAccess::request(VPC_ID, &[]);
    let _ = approve(VpcChange::ReplaceAccess(&clear()?)).exchange(
        clear()?,
        Method::Put,
        &networks,
        Some(r#"{"private_network_ids":[]}"#),
        &format!(r#"{{"vpc_id":"{VPC_ID}","private_network_ids":[]}}"#),
    );
    let disable = || DisableObjectStoragePrivateAccess::request(VPC_ID);
    let _ = approve(VpcChange::DisableAccess(&disable()?)).exchange(
        disable()?,
        Method::Post,
        &format!("{path}/disable"),
        None,
        &data.replace("true", "false"),
    );
    Ok(())
}

#[test]
fn deny_implicit_default_replay_cross_scope_and_invalid_subnets() -> Result<()> {
    let delete = DeleteVPC::request(VPC_ID)?;
    let default = observed_vpc(
        &vpc()
            .replace("false", "true")
            .replace(r#""tags""#, r#""private_network_count":0,"tags""#),
    )?;
    approve(VpcChange::DeleteVpc(&delete, &default, false)).rejects(&delete, ContractError::Intent);
    let busy = observed_vpc(&vpc().replace(r#""tags""#, r#""private_network_count":1,"tags""#))?;
    approve(VpcChange::DeleteVpc(&delete, &busy, false)).rejects(&delete, ContractError::Intent);
    let req = EnableRouting::request(VPC_ID)?;
    approve(VpcChange::EnableRouting(&req, &busy)).rejects(&req, ContractError::Intent);
    let edit = UpdateVPC::request(VPC_ID)?.with(UpdateVPC::NAME, "new")?;
    cx().rejects(&edit, ContractError::Intent);
    let approved = approve(VpcChange::UpdateVpc(&edit));
    approved.rejects(&delete, ContractError::Intent);
    approved.rejects(
        &UpdateVPC::request(VPC_ID)?.with(UpdateVPC::NAME, "changed")?,
        ContractError::Intent,
    );
    Case {
        locality: Locality::Regional(Region::NlAms),
        ..approved
    }
    .rejects(&edit, ContractError::Scope);
    Case {
        account: AccountScope::Project(ok(ProjectId::new(PEER))),
        ..approved
    }
    .rejects(&edit, ContractError::Scope);
    let empty = UpdateVPC::request(VPC_ID)?;
    approve(VpcChange::UpdateVpc(&empty)).rejects(&empty, ContractError::Missing);
    let null = UpdateVPC::request(VPC_ID)?.with_null(UpdateVPC::NAME)?;
    approve(VpcChange::UpdateVpc(&null)).rejects(&null, ContractError::Value);
    for cidr in [
        "0.0.0.0/0",
        "10.0.0.1/24",
        "10.0.0.0/32",
        "100.64.0.0/24",
        "ff00::/64",
        "169.254.0.0/16",
    ] {
        let subnets = [cidr];
        let req = CreatePrivateNetwork::request("lan", PROJECT)?
            .with(CreatePrivateNetwork::SUBNETS, &subnets)?;
        approve(VpcChange::CreatePrivateNetwork(&req)).rejects(&req, ContractError::Value);
    }
    let req = CreatePrivateNetwork::request("lan", PROJECT)?.with(
        CreatePrivateNetwork::SUBNETS,
        &["10.0.0.0/24", "10.0.0.0/25"],
    )?;
    approve(VpcChange::CreatePrivateNetwork(&req)).rejects(&req, ContractError::Combination);
    let same = CreateVPCConnector::request("link", VPC_ID, VPC_ID)?;
    approve(VpcChange::CreateConnector(&same)).rejects(&same, ContractError::Combination);
    let empty = EnableObjectStoragePrivateAccess::request(VPC_ID, &[])?;
    approve(VpcChange::EnableAccess(&empty)).rejects(&empty, ContractError::Missing);
    Ok(())
}
