use super::*;

fn get<O: Operation>(request: Record<'_, O>, path: &str, data: &str) -> ControlResponse<O> {
    assert_eq!(O::RISK, Risk::Read);
    let response = zonal().exchange(request, Method::Get, &format!("{BASE}/{path}"), None, data);
    if O::ID.contains("/List") {
        assert_eq!(response.page().map(Page::count), Some(1));
    } else {
        assert!(response.page().is_none());
    }
    response
}

#[test]
fn balancer_and_type_inventory() -> Result<()> {
    let reply = lb().replace("ready", "future_state");
    let res = get(GetLb::request(LB)?, &format!("lbs/{LB}"), &reply);
    assert!(
        res.data()?
            .get(Lb::STATUS)?
            .required()?
            .inspect(|s| s == "future_state")?
    );
    let list = ListLbs::request()?
        .with(ListLbs::NAME, "edge")?
        .with(ListLbs::ORDER_BY, "name_asc")?
        .with(ListLbs::PAGE_SIZE, 2)?
        .with(ListLbs::PAGE, 1)?
        .with(ListLbs::PROJECT_ID, PROJECT)?
        .with(ListLbs::TAGS, &["live", "blue"])?
        .with(ListLbs::LB_IDS, &[LB, INSTANCE])?;
    let path = format!(
        "lbs?name=edge&order_by=name_asc&page_size=2&page=1&project_id={PROJECT}&tags=live&tags=blue&lb_ids={LB}&lb_ids={INSTANCE}"
    );
    let res = get(list, &path, &page("lbs", &lb()));
    assert_eq!(res.page().and_then(Page::total), Some(1));
    let types = ListLbTypes::request()?
        .with(ListLbTypes::PAGE, 1)?
        .with(ListLbTypes::PAGE_SIZE, 2)?;
    let _ = get(
        types,
        "lb-types?page=1&page_size=2",
        &page(
            "lb_types",
            r#"{"name":"LB-S","stock_status":"available","bandwidth":"18446744073709551615","zone":"fr-par-1"}"#,
        ),
    );
    Ok(())
}

#[test]
fn type_catalog_retains_requested_item_caps_when_server_ignores_page_size() -> Result<()> {
    let c = Case {
        account: AccountScope::Unscoped,
        locality: zonal().locality,
        ..Case::default()
    };
    let path = format!("{BASE}/lb-types");
    let item =
        r#"{"name":"LB-S","stock_status":"available","bandwidth":"1000000000","zone":"fr-par-1"}"#;
    let next = item.replace("LB-S", "LB-M");
    let body = format!(r#"{{"lb_types":[{item},{next}],"total_count":2}}"#);
    let response = c.exchange(ListLbTypes::request()?, Method::Get, &path, None, &body);
    assert_eq!(response.page().and_then(Page::total), Some(2));
    assert_eq!(response.page().map(Page::count), Some(2));
    c.rejects_body(
        &ListLbTypes::request()?.with(ListLbTypes::PAGE_SIZE, 1)?,
        &format!("{path}?page_size=1"),
        &body,
    );
    for bad in [
        body.replace("LB-M", "LB-S"),
        body.replace("fr-par-1", "fr-par-2"),
        body.replace("count\":2", "count\":1"),
    ] {
        c.rejects_body(&ListLbTypes::request()?, &path, &bad);
    }
    Ok(())
}

#[test]
fn abbreviated_relations_tcp_and_organization_filter() -> Result<()> {
    let tcp = backend().replace(r#""http""#, r#""tcp""#).replace(
        r#""pool""#,
        r#""health_check":{"port":65535,"tcp_config":{},"check_delay":3000,"check_timeout":1000},"pool""#,
    );
    let _ = get(
        GetBackend::request(BACK)?,
        &format!("backends/{BACK}"),
        &tcp,
    );
    let summary = frontend()
        .replace(&backend(), &format!(r#"{{"id":"{BACK}"}}"#))
        .replace(
            &format!(r#""id":"{LB}""#),
            &format!(r#""id":"{LB}","status":"ready""#),
        );
    let _ = get(
        GetFrontend::request(FRONT)?,
        &format!("frontends/{FRONT}"),
        &summary,
    );
    let cx = Case {
        account: org(),
        ..zonal()
    };
    let _ = cx.exchange(
        ListLbs::request()?.with(ListLbs::ORGANIZATION_ID, ORG)?,
        Method::Get,
        &format!("{BASE}/lbs?organization_id={ORG}"),
        None,
        &page("lbs", &lb()),
    );
    Ok(())
}

#[test]
fn backend_frontend_and_acl() -> Result<()> {
    let _ = get(
        GetBackend::request(BACK)?,
        &format!("backends/{BACK}"),
        &backend(),
    );
    let _ = get(
        ListBackends::request(LB)?
            .with(ListBackends::NAME, "web")?
            .with(ListBackends::ORDER_BY, "created_at_desc")?
            .with(ListBackends::PAGE_SIZE, 1)?,
        &format!("lbs/{LB}/backends?name=web&order_by=created_at_desc&page_size=1"),
        &page("backends", &backend()),
    );
    let _ = get(
        GetFrontend::request(FRONT)?,
        &format!("frontends/{FRONT}"),
        &frontend(),
    );
    let _ = get(
        ListFrontends::request(LB)?
            .with(ListFrontends::NAME, "web")?
            .with(ListFrontends::PAGE, 1)?,
        &format!("lbs/{LB}/frontends?name=web&page=1"),
        &page("frontends", &frontend()),
    );
    let _ = get(GetAcl::request(ACL)?, &format!("acls/{ACL}"), &acl());
    let _ = get(
        ListAcls::request(FRONT)?
            .with(ListAcls::NAME, "ops")?
            .with(ListAcls::PAGE_SIZE, 1)?,
        &format!("frontends/{FRONT}/acls?page_size=1&name=ops"),
        &page("acls", &acl()),
    );
    Ok(())
}

#[test]
fn certificate_subscriber_and_routes() -> Result<()> {
    let _ = get(
        GetCertificate::request(CERT)?,
        &format!("certificates/{CERT}"),
        &certificate(),
    );
    let _ = get(
        ListCertificates::request(LB)?.with(ListCertificates::NAME, "site")?,
        &format!("lbs/{LB}/certificates?name=site"),
        &page("certificates", &certificate()),
    );
    let _ = get(
        GetSubscriber::request(SUB)?,
        &format!("subscribers/{SUB}"),
        &subscriber(),
    );
    let _ = get(
        ListSubscriber::request()?
            .with(ListSubscriber::NAME, "alerts")?
            .with(ListSubscriber::ORGANIZATION_ID, ORG)?
            .with(ListSubscriber::PROJECT_ID, PROJECT)?,
        &format!("subscribers?name=alerts&organization_id={ORG}&project_id={PROJECT}"),
        &page("subscribers", &subscriber()),
    );
    let _ = get(
        GetRoute::request(RULE)?,
        &format!("routes/{RULE}"),
        &route(),
    );
    let _ = get(
        ListRoutes::request()?.with(ListRoutes::FRONTEND_ID, FRONT)?,
        &format!("routes?frontend_id={FRONT}"),
        &page("routes", &route()),
    );
    Ok(())
}

#[test]
fn address_and_network_references_bind_their_own_ids_and_region() -> Result<()> {
    let cx = zonal();
    let address = format!("srn://ipam.scw.eu/regions/fr-par/ips/{NET}");
    let flexible = ip().replace(
        r#""lb_id":null"#,
        &format!(r#""lb_id":null,"ipam_ip_id":"{NET}","ipam_ip_srn":"{address}""#),
    );
    let path = format!("ips/{IP}");
    let response = get(GetIp::request(IP)?, &path, &flexible);
    response
        .data()?
        .get(Ip::IPAM_IP_SRN)?
        .required()?
        .inspect(|text| assert_eq!(text, address))?;
    for wrong in [
        address.replace(NET, IP),
        address.replace("fr-par", "nl-ams"),
        address.replace("ipam.", "lb."),
    ] {
        cx.rejects_body(
            &GetIp::request(IP)?,
            &format!("{BASE}/{path}"),
            &flexible.replace(&address, &wrong),
        );
    }
    let nullable = ip().replace(
        r#""lb_id":null"#,
        r#""lb_id":null,"ipam_ip_id":null,"ipam_ip_srn":null"#,
    );
    let reply = get(GetIp::request(IP)?, &path, &nullable);
    assert!(matches!(
        reply.data()?.get(Ip::IPAM_IP_SRN)?,
        Presence::Null
    ));
    let name = format!("srn://vpc.scw.eu/regions/fr-par/private-networks/{NET}");
    let linked = network().replace(
        r#""status""#,
        &format!(r#""private_network_srn":"{name}","status""#),
    );
    let networks = page("private_network", &linked);
    let path = format!("lbs/{LB}/private-networks");
    let _ = get(ListLbPrivateNetworks::request(LB)?, &path, &networks);
    cx.rejects_body(
        &ListLbPrivateNetworks::request(LB)?,
        &format!("{BASE}/{path}"),
        &networks.replace(&name, &name.replace(NET, IP)),
    );
    Ok(())
}

#[test]
fn private_network_failover_and_ip_filters() -> Result<()> {
    let _ = get(
        ListLbPrivateNetworks::request(LB)?.with(ListLbPrivateNetworks::PAGE_SIZE, 1)?,
        &format!("lbs/{LB}/private-networks?page_size=1"),
        &page("private_network", &network()),
    );
    let groups = ListFailoverGroups::request(PROJECT)?
        .with(ListFailoverGroups::LB_ID, LB)?
        .with(ListFailoverGroups::IPAM_ID, IP)?;
    let data = format!(
        r#"{{"failover_groups":[{{"ipam_id":"{IP}","lbs":[{{"lb_id":"{LB}","lb_zone":"fr-par-1","active":true}},{{"lb_id":"{INSTANCE}","lb_zone":"fr-par-2","active":false}}]}}],"total_count":"4294967296"}}"#
    );
    let reply = get(
        groups,
        &format!("failover-groups?project_id={PROJECT}&lb_id={LB}&ipam_id={IP}"),
        &data,
    );
    assert_eq!(reply.page().and_then(Page::total), Some(4_294_967_296));
    let _ = get(GetIp::request(IP)?, &format!("ips/{IP}"), &ip());
    let ips = ListIPs::request()?
        .with(ListIPs::IP_ADDRESS, "2001:db8::1")?
        .with(ListIPs::PROJECT_ID, PROJECT)?
        .with(ListIPs::IP_TYPE, "ipv6")?
        .with(ListIPs::TAGS, &["blue", "other"])?;
    let _ = get(
        ips,
        &format!(
            "ips?ip_address=2001%3Adb8%3A%3A1&project_id={PROJECT}&ip_type=ipv6&tags=blue&tags=other"
        ),
        &page("ips", &ip()),
    );
    Ok(())
}

#[test]
fn both_statistics_shapes() -> Result<()> {
    let _ = get(
        GetLbStats::request(LB)?.with(GetLbStats::BACKEND_ID, BACK)?,
        &format!("lbs/{LB}/stats?backend_id={BACK}"),
        &format!(r#"{{"backend_servers_stats":[{}]}}"#, stats()),
    );
    let _ = get(
        ListBackendStats::request(LB)?
            .with(ListBackendStats::PAGE_SIZE, 1)?
            .with(ListBackendStats::BACKEND_ID, BACK)?,
        &format!("lbs/{LB}/backend-stats?page_size=1&backend_id={BACK}"),
        &page("backend_servers_stats", &stats()),
    );
    Ok(())
}
