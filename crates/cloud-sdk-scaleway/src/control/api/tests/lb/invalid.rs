use super::*;

#[test]
fn no_implicit_broadening_or_sensitive_access() -> Result<()> {
    let cx = zonal();
    let plain = Case {
        intent: Intent::default(),
        ..cx
    };
    plain.rejects(&GetCertificate::request(CERT)?, ContractError::Intent);
    plain.rejects(&GetSubscriber::request(SUB)?, ContractError::Intent);
    plain.rejects(&GetLbStats::request(LB)?, ContractError::Intent);
    cx.rejects(&ListLbs::request()?, ContractError::Scope);
    cx.rejects(
        &ListIPs::request()?.with(ListIPs::ORGANIZATION_ID, ORG)?,
        ContractError::Scope,
    );
    cx.rejects(&ListRoutes::request()?, ContractError::Scope);
    cx.rejects(
        &ListSubscriber::request()?.with(ListSubscriber::PROJECT_ID, LB)?,
        ContractError::Scope,
    );
    cx.rejects(&GetLb::request("not-a-uuid")?, ContractError::Value);
    cx.rejects(
        &ListLbs::request()?
            .with(ListLbs::PROJECT_ID, PROJECT)?
            .with(ListLbs::LB_IDS, &[LB, LB])?,
        ContractError::Duplicate,
    );
    cx.rejects(
        &ListIPs::request()?
            .with(ListIPs::PROJECT_ID, PROJECT)?
            .with(ListIPs::IP_ADDRESS, "192.0.2.1")?
            .with(ListIPs::IP_TYPE, "ipv6")?,
        ContractError::Scope,
    );
    cx.rejects(
        &ListBackendStats::request(LB)?.with(ListBackendStats::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    assert!(GetLb::route(Locality::Global).is_err());
    assert!(GetLb::route(Locality::Zonal(Zone::ItMil1)).is_err());
    Ok(())
}

#[test]
fn account_resource_srn_and_filter_must_agree() -> Result<()> {
    let cx = zonal();
    let req = GetLb::request(LB)?;
    let path = format!("{BASE}/lbs/{LB}");
    for data in [
        lb().replace(LB, IP),
        lb().replace(PROJECT, IP),
        lb().replace(ORG, IP),
        lb().replace("fr-par-1", "fr-par-2"),
        lb().replace("/lbs/", "/acls/"),
        lb().replace(&format!("/lbs/{LB}"), &format!("/lbs/{BACK}")),
        lb().replace("ready", ""),
        lb().replace(r#""status""#, r#""backend_count":-1,"status""#),
    ] {
        cx.rejects_body(&req, &path, &data);
    }
    let list = ListLbs::request()?
        .with(ListLbs::PROJECT_ID, PROJECT)?
        .with(ListLbs::TAGS, &["live"])?
        .with(ListLbs::LB_IDS, &[LB])?;
    let path = format!("{BASE}/lbs?project_id={PROJECT}&tags=live&lb_ids={LB}");
    for data in [lb().replace(LB, BACK), lb().replace("live", "other")] {
        cx.rejects_body(&list, &path, &page("lbs", &data));
    }
    let list = ListBackends::request(LB)?;
    let path = format!("{BASE}/lbs/{LB}/backends");
    cx.rejects_body(&list, &path, &page("backends", &backend().replace(LB, NET)));
    cx.rejects_body(
        &list,
        &path,
        &format!(r#"{{"backends":[{0},{0}],"total_count":2}}"#, backend()),
    );
    cx.rejects_body(
        &list,
        &path,
        &page("backends", &backend()).replace("count\":1", "count\":0"),
    );
    Ok(())
}

#[test]
fn reject_observed_protocol_and_association_conflicts() -> Result<()> {
    let cx = zonal();
    let req = GetFrontend::request(FRONT)?;
    let path = format!("{BASE}/frontends/{FRONT}");
    for data in [
        frontend().replacen(LB, IP, 1),
        frontend().replace("443", "65536"),
        frontend().replace("192.0.2.1", "http://192.0.2.1"),
        frontend().replace(r#""http""#, r#""http\r\nBad""#),
        frontend().replace(r#""pool""#, r#""health_check":{"port":-1},"pool""#),
    ] {
        cx.rejects_body(&req, &path, &data);
    }
    cx.rejects_body(
        &GetRoute::request(RULE)?,
        &format!("{BASE}/routes/{RULE}"),
        &route().replace(r#""host_header""#, r#""path_begin":"/app","host_header""#),
    );
    cx.rejects_body(
        &GetAcl::request(ACL)?,
        &format!("{BASE}/acls/{ACL}"),
        &acl().replace("/24", "/33"),
    );
    let req = ListFailoverGroups::request(PROJECT)?;
    let path = format!("{BASE}/failover-groups?project_id={PROJECT}");
    let peer = |id, zone| format!(r#"{{"lb_id":"{id}","lb_zone":"{zone}","active":true}}"#);
    for other in [peer(LB, "nl-ams-1"), peer(IP, "fr-par-1")] {
        let data = format!(
            r#"{{"ipam_id":"{IP}","lbs":[{other},{}]}}"#,
            peer(LB, "fr-par-1")
        );
        cx.rejects_body(&req, &path, &page("failover_groups", &data));
    }
    Ok(())
}

#[test]
fn never_follow_a_uri_or_expose_certificate_material() -> Result<()> {
    for uri in [
        "https://user@example.test",
        "file:///test",
        "https://x.test/%0d",
        "https://x.test/#f",
    ] {
        zonal().rejects_body(
            &GetSubscriber::request(SUB)?,
            &format!("{BASE}/subscribers/{SUB}"),
            &subscriber().replace("https://notify.example.test/hook", uri),
        );
    }
    for field in [
        r#""private_key":"not-key-material""#,
        r#""certificate_chain":"unexpected""#,
        r#""status_details":"-----BEGIN PRIVATE KEY-----""#,
        r#""extra":[{"privateKey":"unexpected"}]"#,
        r#""unexpected":{"chain":["-----BEGIN CERTIFICATE-----"]}"#,
    ] {
        let data = certificate().replace(r#""status""#, &format!("{field},\"status\""));
        zonal().rejects_body(
            &GetCertificate::request(CERT)?,
            &format!("{BASE}/certificates/{CERT}"),
            &data,
        );
    }
    Ok(())
}

#[test]
fn statistics_are_linear_and_preserve_backend_identity() -> Result<()> {
    let cx = zonal();
    let req = GetLbStats::request(LB)?.with(GetLbStats::BACKEND_ID, BACK)?;
    let path = format!("{BASE}/lbs/{LB}/stats?backend_id={BACK}");
    let row = stats();
    for invalid in [
        row.replace(BACK, IP),
        row.replace("2001:db8::1", "not-an-ip"),
    ] {
        cx.rejects_body(
            &req,
            &path,
            &format!(r#"{{"backend_servers_stats":[{invalid}]}}"#),
        );
    }
    let rows = (1..=512)
        .map(|i| row.replace("2001:db8::1", &format!("2001:db8::{i:x}")))
        .collect::<alloc::vec::Vec<_>>()
        .join(",");
    let data = format!(r#"{{"backend_servers_stats":[{rows}]}}"#);
    let headers = [RequestHeader::accept(MediaType::JSON)];
    let expected = ExpectedRequest::new(Method::Get, ok(RequestTarget::new(&path)))
        .with_headers(ok(RequestHeaders::new(&headers)));
    let received = ResponseFixture::success(ok(FixtureBody::new(data.as_bytes())))
        .with_content_type("application/json");
    let cases = [MockExchange::new(expected, received)];
    let client = cx.client::<GetLbStats>(&cases);
    let mut buffer = alloc::vec![0;data.len()];
    let out = ok(client.read_blocking(&req, cx.intent, WALL, &mut buffer, &mut [0; 1024]));
    assert_eq!(
        out.data()?
            .get(LbStats::BACKEND_SERVERS_STATS)?
            .required()?
            .iter()
            .count(),
        512
    );
    assert!(client.transport.is_complete());
    assert!(buffer.iter().all(|b| *b == 0));
    Ok(())
}
