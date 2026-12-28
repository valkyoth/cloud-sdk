use super::*;

#[test]
fn no_implicit_account_geography_or_sensitive_access() -> Result<()> {
    Case {
        intent: Intent::default(),
        ..cx()
    }
    .rejects(&GetVPC::request(VPC_ID)?, ContractError::Intent);
    Case {
        account: AccountScope::Unscoped,
        ..cx()
    }
    .rejects(&GetIP::request(IP_ID)?, ContractError::Scope);
    cx().rejects(&ListVPCs::request()?, ContractError::Scope);
    cx().rejects(
        &ListIPs::request()?.with(ListIPs::PROJECT_ID, ORG)?,
        ContractError::Scope,
    );
    experimental().rejects(&ListRoutesWithNexthop::request()?, ContractError::Scope);
    cx().rejects(
        &ListIPs::request()?
            .with(ListIPs::PROJECT_ID, PROJECT)?
            .with(ListIPs::ZONAL, "pl-waw-2")?,
        ContractError::Scope,
    );
    assert!(GetIP::route(Locality::Global).is_err());
    Ok(())
}

#[test]
fn selectors_must_be_unambiguous_and_bounded() -> Result<()> {
    let list = || ListIPs::request()?.with(ListIPs::PROJECT_ID, PROJECT);
    for value in [
        "",
        "aa:bb:cc:dd:ee",
        "00:00:00:00:00:00",
        "01:00:00:00:00:01",
        "02:00:00:00:0g:00",
    ] {
        cx().rejects(
            &list()?.with(ListIPs::MAC_ADDRESS, value)?,
            ContractError::Value,
        );
    }
    cx().rejects(
        &list()?
            .with(ListIPs::RESOURCE_ID, NIC)?
            .with(ListIPs::RESOURCE_IDS, &[NIC])?,
        ContractError::Combination,
    );
    cx().rejects(
        &list()?
            .with(ListIPs::SUBNET_ID, SUBNET)?
            .with(ListIPs::SOURCE_VPC_ID, VPC_ID)?,
        ContractError::Combination,
    );
    cx().rejects(
        &list()?
            .with(ListIPs::ATTACHED, false)?
            .with(ListIPs::RESOURCE_TYPE, "custom")?,
        ContractError::Combination,
    );
    cx().rejects(
        &list()?.with(ListIPs::IP_IDS, &[IP_ID, IP_ID])?,
        ContractError::Duplicate,
    );
    cx().rejects(
        &list()?.with(ListIPs::IP_IDS, &[IP_ID; 257])?,
        ContractError::Limit,
    );
    cx().rejects(
        &list()?.with(ListIPs::PRIVATE_NETWORK_ID, "fr-par/unknown")?,
        ContractError::Value,
    );
    cx().rejects(
        &list()?.with(ListIPs::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    cx().rejects(&list()?.with(ListIPs::PAGE, 0)?, ContractError::Value);
    cx().rejects(
        &ListVPCConnectors::request()?
            .with(ListVPCConnectors::PROJECT_ID, PROJECT)?
            .with(ListVPCConnectors::VPC_ID, VPC_ID)?
            .with(ListVPCConnectors::TARGET_VPC_ID, VPC_ID)?,
        ContractError::Combination,
    );
    let select = || ListRoutesWithNexthop::request()?.with(ListRoutesWithNexthop::VPC_ID, VPC_ID);
    experimental().rejects(
        &select()?
            .with(ListRoutesWithNexthop::CONTAINS, "::/0")?
            .with(ListRoutesWithNexthop::IS_IPV6, false)?,
        ContractError::Combination,
    );
    experimental().rejects(
        &select()?
            .with(ListRoutesWithNexthop::NEXTHOP_VPC_CONNECTOR_ID, CONNECTOR)?
            .with(ListRoutesWithNexthop::NEXTHOP_RESOURCE_ID, NIC)?,
        ContractError::Combination,
    );
    Ok(())
}

#[test]
fn mismatched_identity_and_subnet_membership_cannot_survive_decode() -> Result<()> {
    let request = GetPrivateNetwork::request(PN)?;
    let path = format!("{V}/private-networks/{PN}");
    for data in [
        network().replacen(PN, PEER, 1),
        network().replacen(ORG, PROJECT, 1),
        network().replace(PROJECT, PEER),
        network().replacen("fr-par", "nl-ams", 1),
        network().replace("10.0.0.0/24", "10.0.0.7/24"),
        network().replace(&subnet(), &subnet().replace(PROJECT, PEER)),
        network().replace(&subnet(), &subnet().replace(VPC_ID, PEER)),
        network().replace(&subnet(), &subnet().replace(PN, PEER)),
        network().replace(&subnet(), &subnet().replace("fr-par", "it-mil")),
        network().replace(
            &subnet(),
            &format!(
                "{},{}",
                subnet(),
                subnet().replace(SUBNET, PEER).replace("/24", "/25")
            ),
        ),
    ] {
        cx().rejects_body(&request, &path, &data);
    }
    for bad in [
        vpc().replace("/regions/fr-par", "/regions/pl-waw"),
        vpc().replace(&format!("/vpcs/{VPC_ID}"), &format!("/vpcs/{PEER}")),
    ] {
        cx().rejects_body(
            &GetVPC::request(VPC_ID)?,
            &format!("{V}/vpcs/{VPC_ID}"),
            &bad,
        );
    }
    cx().rejects_body(
        &GetVPCConnector::request(CONNECTOR)?,
        &format!("{V}/vpc-connectors/{CONNECTOR}"),
        &connector().replace("peered", "orphan"),
    );
    cx().rejects_body(&ListSubnetOverlaps::request(CONNECTOR)?,&format!("{V}/vpc-connectors/{CONNECTOR}/subnet-overlaps"),
        &format!(r#"{{"subnet_overlaps":[{{"subnet_id":"{SUBNET}","target_subnet_id":"{NIC}","subnet":"10.0.0.0/24","target_subnet":"10.0.1.0/24"}}],"total_count":1}}"#));
    Ok(())
}

#[test]
fn every_list_item_must_fit_the_selection() -> Result<()> {
    let req = ListVPCs::request()?
        .with(ListVPCs::PROJECT_ID, PROJECT)?
        .with(ListVPCs::PAGE_SIZE, 2)?;
    let path = format!("{V}/vpcs?page_size=2&project_id={PROJECT}");
    let other = vpc().replace(VPC_ID, PEER);
    for data in [
        format!(
            r#"{{"vpcs":[{},{}],"total_count":2}}"#,
            vpc(),
            other.replace(PROJECT, NIC)
        ),
        format!(r#"{{"vpcs":[{},{}],"total_count":2}}"#, vpc(), vpc()),
        format!(r#"{{"vpcs":[{},{}],"total_count":1}}"#, vpc(), other),
        format!(
            r#"{{"vpcs":[{},{},{}],"total_count":3}}"#,
            vpc(),
            other,
            vpc().replace(VPC_ID, NIC)
        ),
        r#"{"vpcs":[]}"#.into(),
        r#"{"vpcs":[],"total_count":1,"total_count":0}"#.into(),
    ] {
        cx().rejects_body(&req, &path, &data);
    }
    Ok(())
}

#[test]
fn cidr_boundaries_use_the_core_ip_grammar_not_proto_numbers() -> Result<()> {
    use core::net::IpAddr;
    for addr in [
        "192.0.2.1",
        "0.0.0.0",
        "255.255.255.255",
        "::",
        "2001:DB8::a",
        "::ffff:192.0.2.1",
        "010.0.0.1",
        "192.0.2",
        "[::1]",
        "fe80::a%2",
        ":::",
        "1::1::1",
        "127.1",
        "127.0.0.1 ",
    ] {
        let expected = addr
            .parse::<IpAddr>()
            .is_ok_and(|v| !matches!(v,IpAddr::V6(v6) if v6.to_ipv4_mapped().is_some()));
        let request = ListIngressRules::request()?
            .with(ListIngressRules::PROJECT_ID, PROJECT)?
            .with(ListIngressRules::NEXTHOP_RESOURCE_IP, addr)?;
        let client = cx().client::<ListIngressRules>(&[]);
        assert_eq!(client.prepare(&request, cx().intent).is_ok(), expected);
    }
    let client = cx().client::<ListRoutesWithNexthop>(&[]);
    let check = |range: &str| -> Result<()> {
        let req = ListRoutesWithNexthop::request()?
            .with(ListRoutesWithNexthop::VPC_ID, VPC_ID)?
            .with(ListRoutesWithNexthop::CONTAINS, range)?;
        let _ = client.prepare(&req, experimental().intent)?;
        Ok(())
    };
    for n in 0..=129 {
        assert_eq!(check(&format!("192.0.2.123/{n}")).is_ok(), n <= 32);
        assert_eq!(check(&format!("2001:db8::abc/{n}")).is_ok(), n <= 128);
    }
    for suffix in [
        "",
        "+8",
        "-1",
        "00",
        "1.0",
        "1e1",
        " 8",
        "8 ",
        "8/8",
        "255.0.0.0",
        "99999999",
    ] {
        assert_eq!(
            check(&format!("10.0.0.1/{suffix}")),
            Err(ContractError::Value)
        );
    }
    Ok(())
}

#[test]
fn routes_rules_and_acl_reject_wrong_families_ranges_and_policies() -> Result<()> {
    for data in [
        ACL.replace("65535", "65536"),
        ACL.replacen("443", "444", 1),
        ACL.replace("10.0.0.7/24", "::/0"),
        ACL.replace("accept", "unknown_action"),
        ACL.replace("drop", "unknown_action"),
        ACL.replace("TCP", "INVALID"),
    ] {
        cx().rejects_body(
            &GetAcl::request(VPC_ID, false)?,
            &format!("{V}/vpcs/{VPC_ID}/acl-rules?is_ipv6=false"),
            &data,
        );
    }
    cx().rejects_body(
        &GetIngressRule::request(RULE)?,
        &format!("{V}/ingress-rules/{RULE}"),
        &ingress().replace("fd01::1", "192.0.2.1"),
    );
    for data in [
        route().replace("10.8.0.0", "10.8.0.1"),
        route().replace("null", &format!(r#""{CONNECTOR}""#)),
        route().replace("fr-par", "nl-ams"),
    ] {
        cx().rejects_body(
            &GetRoute::request(ROUTE)?,
            &format!("{V}/routes/{ROUTE}"),
            &data,
        );
    }
    let req = ListRoutesWithNexthop::request()?
        .with(ListRoutesWithNexthop::VPC_ID, VPC_ID)?
        .with(ListRoutesWithNexthop::CONTAINS, "10.8.0.0/17")?;
    experimental().rejects_body(
        &req,
        &format!("{V}/routes-with-nexthop?vpc_id={VPC_ID}&contains=10.8.0.0%2F17"),
        &format!(r#"{{"routes":[{{"route":{}}}],"total_count":1}}"#, route()),
    );
    Ok(())
}

#[test]
fn allocations_cannot_change_association_or_pool() -> Result<()> {
    let list = ListIPs::request()?
        .with(ListIPs::PROJECT_ID, PROJECT)?
        .with(ListIPs::RESOURCE_ID, NIC)?
        .with(ListIPs::PRIVATE_NETWORK_ID, PN)?;
    let path = format!("{I}?project_id={PROJECT}&resource_id={NIC}&private_network_id={PN}");
    for data in [
        attached().replace(NIC, PEER),
        attached().replace(PN, PEER),
        allocation(),
        attached().replace("private_network_id", "subnet_id"),
        attached().replace(
            "private_network_id",
            r#"regional":true,"private_network_id"#,
        ),
        attached().replace("10.0.0.7/24", "10.0.0.7"),
        attached().replace("false", "true"),
    ] {
        cx().rejects_body(
            &list,
            &path,
            &format!(r#"{{"ips":[{data}],"total_count":1}}"#),
        );
    }
    let path = format!("{I}/{IP_ID}");
    for data in [
        allocation().replace(&format!(r#""private_network_id":"{PN}""#), ""),
        allocation().replace(
            &format!(r#""private_network_id":"{PN}""#),
            r#""zonal":"nl-ams-2""#,
        ),
        allocation().replace(
            r#""is_ipv6""#,
            r#""reverses":[{"hostname":"host.example","address":"10.0.1.1"}],"is_ipv6""#,
        ),
    ] {
        cx().rejects_body(&GetIP::request(IP_ID)?, &path, &data);
    }
    Ok(())
}

#[test]
fn regional_and_zonal_are_distinct_selections() -> Result<()> {
    let list_ips = || ListIPs::request()?.with(ListIPs::PROJECT_ID, PROJECT);
    let req = list_ips()?.with(ListIPs::REGIONAL, false)?;
    let path = format!("{I}?project_id={PROJECT}&regional=false");
    let public = allocation().replace(
        &format!(r#""private_network_id":"{PN}""#),
        r#""regional":true"#,
    );
    cx().rejects_body(
        &req,
        &path,
        &format!(r#"{{"ips":[{public}],"total_count":1}}"#),
    );
    let _ = list(cx(), req, &path, "ips", &allocation());
    let _ = list(
        cx(),
        list_ips()?.with(ListIPs::REGIONAL, true)?,
        &format!("{I}?project_id={PROJECT}&regional=true"),
        "ips",
        &public,
    );
    cx().rejects_body(
        &GetAcl::request(VPC_ID, false)?,
        &format!("{V}/vpcs/{VPC_ID}/acl-rules?is_ipv6=false"),
        &format!(r#"{{"vpc_id":"{PEER}","default_policy":"drop","rules":[]}}"#),
    );
    Ok(())
}

#[test]
fn no_cross_organization_inventory_and_no_unbounded_pages() -> Result<()> {
    let case = Case {
        account: org(),
        ..cx()
    };
    case.rejects(&ListVPCs::request()?, ContractError::Scope);
    let request = || ListVPCs::request()?.with(ListVPCs::ORGANIZATION_ID, ORG);
    let path = format!("{V}/vpcs?organization_id={ORG}");
    let _ = list(case, request()?, &path, "vpcs", &vpc());
    case.rejects_body(
        &request()?,
        &path,
        &format!(
            r#"{{"vpcs":[{}],"total_count":1}}"#,
            vpc().replace(ORG, PEER)
        ),
    );
    let too_many = format!(
        r#"{{"vpcs":[{}{{}}],"total_count":101}}"#,
        "{},".repeat(100)
    );
    case.rejects_body(&request()?, &path, &too_many);
    Ok(())
}
