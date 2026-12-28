use super::*;
use vpn::*;

fn gateway() -> String {
    format!(
        r#"{{{},"srn":"srn://s2s-vpn.scw.eu/zones/fr-par-1/vpn-gateways/{GATEWAY}","status":"active","gateway_type":"VGW-S","private_network_id":"{NETWORK}","zone":"fr-par-1","public_config":{{"ipam_ipv4_id":"{IP}"}},"asn":12876,"connection_ids":["{TUNNEL}"]}}"#,
        identity(GATEWAY)
    )
}

#[test]
fn offer_and_gateway_lifecycle() -> Result<()> {
    let _=cx().exchange(ListVpnGatewayTypes::request()?.with(ListVpnGatewayTypes::PAGE,1)?.with(ListVpnGatewayTypes::PAGE_SIZE,5)?,
        Method::Get,&format!("{VPN}/vpn-gateway-types?page=1&page_size=5"),None,
        r#"{"gateway_types":[{"name":"VGW-S","region":"fr-par","zones":["fr-par-1"],"bandwidth":"1000000000","allowed_connections":"5"}],"total_count":1}"#);
    let path = format!("{VPN}/vpn-gateways");
    let single = CreateVpnGatewayRequestSingleIpTunnel::object()?
        .with(CreateVpnGatewayRequestSingleIpTunnel::IPAM_ID, IP)?;
    let config = CreateVpnGatewayRequestPublicTunnelConfig::object()?.with(
        CreateVpnGatewayRequestPublicTunnelConfig::SINGLE_IPV4_TUNNEL,
        &single,
    )?;
    let create = CreateVpnGateway::request(PROJECT, "edge", "VGW-S", NETWORK)?
        .with(CreateVpnGateway::PUBLIC_TUNNEL_CONFIG, &config)?
        .with(CreateVpnGateway::ZONE, "fr-par-1")?;
    let item = gateway();
    let _=approved(&review::<CreateVpnGateway>(None).vpn_gateway("VGW-S",id(NETWORK),Some(Zone::FrPar1)).reservations([Some(id(IP)),None],[None,None]))
        .exchange(create,Method::Post,&path,
            Some(&format!(r#"{{"project_id":"{PROJECT}","name":"edge","gateway_type":"VGW-S","private_network_id":"{NETWORK}","public_tunnel_config":{{"single_ipv4_tunnel":{{"ipam_id":"{IP}"}}}},"zone":"fr-par-1"}}"#)),&item);
    let _ = cx().exchange(
        ListVpnGateways::request()?
            .with(ListVpnGateways::PROJECT_ID, PROJECT)?
            .with(ListVpnGateways::GATEWAY_TYPES, &["VGW-S"])?
            .with(ListVpnGateways::PRIVATE_NETWORK_IDS, &[NETWORK])?,
        Method::Get,
        &format!("{path}?project_id={PROJECT}&gateway_types=VGW-S&private_network_ids={NETWORK}"),
        None,
        &page("gateways", &item),
    );
    let path = format!("{path}/{GATEWAY}");
    let _ = cx().exchange(
        GetVpnGateway::request(GATEWAY)?,
        Method::Get,
        &path,
        None,
        &item,
    );
    let _ = approved(&review::<UpdateVpnGateway>(Some(GATEWAY))).exchange(
        UpdateVpnGateway::request(GATEWAY)?.with(UpdateVpnGateway::NAME, "edge")?,
        Method::Patch,
        &path,
        Some(r#"{"name":"edge"}"#),
        &item,
    );
    let _ = approved(&review::<DeleteVpnGateway>(Some(GATEWAY)).continuity()).exchange(
        DeleteVpnGateway::request(GATEWAY)?,
        Method::Delete,
        &path,
        None,
        &item.replace("active", "deprovisioning"),
    );
    for wrong in [
        item.replace("fr-par-1", "pl-waw-1"),
        item.replace("/zones/fr-par-1/", "/zones/fr-par-2/"),
        item.replace("/zones/fr-par-1/", "/regions/fr-par/"),
        item.replace(
            &format!("/vpn-gateways/{GATEWAY}"),
            &format!("/vpn-gateways/{CUSTOMER}"),
        ),
        item.replace(TUNNEL, "not-an-id"),
        item.replace(ORG, PROJECT),
    ] {
        cx().rejects_body(&GetVpnGateway::request(GATEWAY)?, &path, &wrong);
    }
    Ok(())
}

#[test]
fn customer_addresses_and_peer_asn() -> Result<()> {
    let path = format!("{VPN}/customer-gateways");
    let item = format!(
        r#"{{{},"public_ipv4":"192.0.2.1","public_ipv6":"2001:db8::1","asn":64512,"connection_ids":[]}}"#,
        identity(CUSTOMER)
    );
    let _=approved(&review::<CreateCustomerGateway>(None).customer(Some("192.0.2.1"),Some("2001:db8::1"),Some(64512))).exchange(
        CreateCustomerGateway::request(PROJECT,"edge",64512)?.with(CreateCustomerGateway::IPV4_PUBLIC,"192.0.2.1")?.with(CreateCustomerGateway::IPV6_PUBLIC,"2001:db8::1")?,
        Method::Post,&path,Some(&format!(r#"{{"project_id":"{PROJECT}","name":"edge","ipv4_public":"192.0.2.1","ipv6_public":"2001:db8::1","asn":64512}}"#)),&item);
    let _ = cx().exchange(
        ListCustomerGateways::request()?
            .with(ListCustomerGateways::PROJECT_ID, PROJECT)?
            .with(ListCustomerGateways::NAME, "edge")?,
        Method::Get,
        &format!("{path}?project_id={PROJECT}&name=edge"),
        None,
        &page("gateways", &item),
    );
    let path = format!("{path}/{CUSTOMER}");
    let _ = cx().exchange(
        GetCustomerGateway::request(CUSTOMER)?,
        Method::Get,
        &path,
        None,
        &item,
    );
    let _ = approved(
        &review::<UpdateCustomerGateway>(Some(CUSTOMER))
            .continuity()
            .customer(None, None, Some(64513)),
    )
    .exchange(
        UpdateCustomerGateway::request(CUSTOMER)?.with(UpdateCustomerGateway::ASN, 64513)?,
        Method::Patch,
        &path,
        Some(r#"{"asn":64513}"#),
        &item.replace("64512", "64513"),
    );
    let _ = approved(&review::<DeleteCustomerGateway>(Some(CUSTOMER)).continuity()).exchange(
        DeleteCustomerGateway::request(CUSTOMER)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn no_cross_region_ipam_or_unreviewed_capacity() -> Result<()> {
    let review = review::<CreateVpnGateway>(None).vpn_gateway("VGW-S", id(NETWORK), None);
    let dual = CreateVpnGatewayRequestDualIpTunnel::object()?
        .with(CreateVpnGatewayRequestDualIpTunnel::IPAM_IPV4_ID, IP)?;
    let config = CreateVpnGatewayRequestPublicTunnelConfig::object()?.with(
        CreateVpnGatewayRequestPublicTunnelConfig::DUAL_IPV4V6_TUNNEL,
        &dual,
    )?;
    let create = CreateVpnGateway::request(PROJECT, "edge", "VGW-S", NETWORK)?
        .with(CreateVpnGateway::PUBLIC_TUNNEL_CONFIG, &config)?;
    approved(&review).rejects(&create, ContractError::Scope);
    approved(
        &review
            .reservations([Some(id(IP)), None], [None, None])
            .vpn_gateway("VGW-L", id(NETWORK), None),
    )
    .rejects(&create, ContractError::Scope);
    approved(
        &review
            .reservations([Some(id(IP)), None], [None, None])
            .vpn_gateway("VGW-S", id(NETWORK), Some(Zone::PlWaw1)),
    )
    .rejects(
        &create.with(CreateVpnGateway::ZONE, "pl-waw-1")?,
        ContractError::Scope,
    );
    approved(&review).rejects(
        &CreateVpnGateway::request(PROJECT, "edge", "VGW-S", NETWORK)?,
        ContractError::Combination,
    );
    Ok(())
}
