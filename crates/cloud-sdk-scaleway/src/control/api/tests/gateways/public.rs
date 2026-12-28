use super::*;

#[test]
fn types_and_gateway_lifecycle() -> Result<()> {
    let path = format!("{ROOT}/gateways");
    let item = gateway();
    let _ = cx().exchange(
        ListGatewayTypes::request()?,
        Method::Get,
        &format!("{ROOT}/gateway-types"),
        None,
        r#"{"types":[{"name":"VPC-GW-S","zone":"fr-par-1","bandwidth":"1000000000"}]}"#,
    );
    let list = ListGateways::request()?
        .with(ListGateways::PAGE_SIZE, 1)?
        .with(ListGateways::PROJECT_ID, PROJECT)?
        .with(ListGateways::TAGS, &["one", "two"])?
        .with(ListGateways::INCLUDE_LEGACY, false)?;
    let result = cx().exchange(
        list,
        Method::Get,
        &format!("{path}?page_size=1&project_id={PROJECT}&tags=one&tags=two&include_legacy=false"),
        None,
        &format!(r#"{{"gateways":[{item}],"total_count":"1"}}"#),
    );
    assert_eq!(result.page().and_then(Page::total), Some(1));
    let create = CreateGateway::request(PROJECT, "edge", "VPC-GW-S", false, false)?
        .with(CreateGateway::ROUTING_TYPE, "vpc")?;
    let _ = approved(review::<CreateGateway>(None).offer("VPC-GW-S")).exchange(create,
        Method::Post,&path,
        Some(&format!(r#"{{"project_id":"{PROJECT}","name":"edge","type":"VPC-GW-S","enable_smtp":false,"enable_bastion":false,"routing_type":"vpc"}}"#)),
        &item);
    let path = format!("{path}/{G}");
    let result = cx().exchange(GetGateway::request(G)?, Method::Get, &path, None, &item);
    assert!(
        result
            .data()?
            .get(Gateway::STATUS)?
            .required()?
            .inspect(|s| s == "running")?
    );
    let _ = approved(review::<UpdateGateway>(Some(G))).exchange(
        UpdateGateway::request(G)?.with(UpdateGateway::ENABLE_SMTP, false)?,
        Method::Patch,
        &path,
        Some(r#"{"enable_smtp":false}"#),
        &item,
    );
    let _ = approved(review::<RefreshSSHKeys>(Some(G)).bastion(false)).exchange(
        RefreshSSHKeys::request(G)?,
        Method::Post,
        &format!("{path}/refresh-ssh-keys"),
        Some("{}"),
        &item,
    );
    let _ = approved(review::<UpgradeGateway>(Some(G)).offer("VPC-GW-S")).exchange(
        UpgradeGateway::request(G)?.with(UpgradeGateway::TYPE_, "VPC-GW-S")?,
        Method::Post,
        &format!("{path}/upgrade"),
        Some(r#"{"type":"VPC-GW-S"}"#),
        &item,
    );
    let _ = approved(review::<DeleteGateway>(Some(G))).exchange(
        DeleteGateway::request(G, false)?,
        Method::Delete,
        &format!("{path}?delete_ip=false"),
        None,
        &item.replace("running", "deleting"),
    );
    Ok(())
}

#[test]
fn gateway_network_ipam_and_explicit_default_route() -> Result<()> {
    let path = format!("{ROOT}/gateway-networks");
    let item = network();
    let result = approved(review::<ListGatewayNetworks>(Some(G))).exchange(
        ListGatewayNetworks::request()?
            .with(ListGatewayNetworks::GATEWAY_IDS, &[G])?
            .with(ListGatewayNetworks::PRIVATE_NETWORK_IDS, &[NET])?
            .with(ListGatewayNetworks::MASQUERADE_ENABLED, true)?,
        Method::Get,
        &format!("{path}?gateway_ids={G}&private_network_ids={NET}&masquerade_enabled=true"),
        None,
        &format!(r#"{{"gateway_networks":[{item}],"total_count":1}}"#),
    );
    assert_eq!(result.page().map(Page::count), Some(1));
    let attach = review::<CreateGatewayNetwork>(Some(G))
        .peer(id(NET))
        .reservation(id(IP_ID))
        .advertise_default_route();
    let _ = approved(attach).exchange(
        CreateGatewayNetwork::request(G,NET,true,true)?.with(CreateGatewayNetwork::IPAM_IP_ID,IP_ID)?,
        Method::Post,&path,
        Some(&format!(r#"{{"gateway_id":"{G}","private_network_id":"{NET}","enable_masquerade":true,"push_default_route":true,"ipam_ip_id":"{IP_ID}"}}"#)),&item);
    let path = format!("{path}/{LINK}");
    let _ = approved(review::<GetGatewayNetwork>(Some(LINK))).exchange(
        GetGatewayNetwork::request(LINK)?,
        Method::Get,
        &path,
        None,
        &item,
    );
    let _ = approved(review::<UpdateGatewayNetwork>(Some(LINK)).advertise_default_route())
        .exchange(
            UpdateGatewayNetwork::request(LINK)?
                .with(UpdateGatewayNetwork::PUSH_DEFAULT_ROUTE, true)?,
            Method::Patch,
            &path,
            Some(r#"{"push_default_route":true}"#),
            &item,
        );
    let _ = approved(review::<DeleteGatewayNetwork>(Some(LINK))).exchange(
        DeleteGatewayNetwork::request(LINK)?,
        Method::Delete,
        &path,
        None,
        &item.replace("ready", "detaching"),
    );
    Ok(())
}

#[test]
fn public_ips_reserve_attach_detach_and_release() -> Result<()> {
    let path = format!("{ROOT}/ips");
    let free = format!(
        r#"{{"id":"{IP_ID}","project_id":"{PROJECT}","organization_id":"{ORG}","zone":"fr-par-1","address":"192.0.2.123","gateway_id":null,"reverse":null}}"#
    );
    let list = ListIPs::request()?
        .with(ListIPs::PROJECT_ID, PROJECT)?
        .with(ListIPs::IS_FREE, true)?;
    let _ = cx().exchange(
        list,
        Method::Get,
        &format!("{path}?project_id={PROJECT}&is_free=true"),
        None,
        &format!(r#"{{"ips":[{free}],"total_count":1}}"#),
    );
    let _ = approved(review::<CreateIP>(None)).exchange(
        CreateIP::request(PROJECT)?,
        Method::Post,
        &path,
        Some(&format!(r#"{{"project_id":"{PROJECT}"}}"#)),
        &free,
    );
    let path = format!("{path}/{IP_ID}");
    let _ = cx().exchange(GetIP::request(IP_ID)?, Method::Get, &path, None, &free);
    let _ = approved(review::<UpdateIP>(Some(IP_ID)).peer(id(G))).exchange(
        UpdateIP::request(IP_ID)?.with(UpdateIP::GATEWAY_ID, G)?,
        Method::Patch,
        &path,
        Some(&format!(r#"{{"gateway_id":"{G}"}}"#)),
        &free.replace(r#""gateway_id":null"#, &format!(r#""gateway_id":"{G}""#)),
    );
    let _ = approved(review::<UpdateIP>(Some(IP_ID)).detach_ip()).exchange(
        UpdateIP::request(IP_ID)?
            .with(UpdateIP::GATEWAY_ID, "")?
            .with(UpdateIP::REVERSE, "")?,
        Method::Patch,
        &path,
        Some(r#"{"reverse":"","gateway_id":""}"#),
        &free,
    );
    let _ = approved(review::<DeleteIP>(Some(IP_ID))).exchange(
        DeleteIP::request(IP_ID)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}
