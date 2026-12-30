use super::*;
use crate::identity::ResourceId;

fn routes<'a>(
    protocol: &'a str,
    existing: &'a [(ResourceId<'a>, &'a Record<'a, RouteMatchInput>)],
) -> LbRoutes<'a> {
    LbRoutes {
        frontend: ok(ResourceId::new(FRONT)),
        frontend_lb: ok(ResourceId::new(LB)),
        backend: ok(ResourceId::new(BACK)),
        backend_lb: ok(ResourceId::new(LB)),
        protocol,
        existing,
    }
}

#[test]
fn route_creation_replacement_and_removal() -> Result<()> {
    let host = RouteMatchInput::object()?.with(RouteMatchInput::HOST_HEADER, "example.test")?;
    let create = CreateRoute::request(FRONT, BACK, &host)?;
    let snapshot = routes("http", &[]);
    let cx = approved(review(&create, LbChange::Add).routes(&snapshot));
    let _ = cx.exchange(CreateRoute::request(FRONT,BACK,&host)?, Method::Post,
        &format!("{BASE}/routes"),
        Some(&format!(r#"{{"frontend_id":"{FRONT}","backend_id":"{BACK}","match":{{"host_header":"example.test"}}}}"#)),
        &route());
    let path = RouteMatchInput::object()?.with(RouteMatchInput::PATH_BEGIN, "/app")?;
    let update = UpdateRoute::request(RULE, BACK, &path)?;
    let current = [(ok(ResourceId::new(RULE)), &host)];
    let snapshot = routes("http", &current);
    let cx = approved(review(&update, LbChange::Replace).routes(&snapshot));
    let _ = cx.exchange(
        UpdateRoute::request(RULE, BACK, &path)?,
        Method::Put,
        &format!("{BASE}/routes/{RULE}"),
        Some(&format!(
            r#"{{"backend_id":"{BACK}","match":{{"path_begin":"/app"}}}}"#
        )),
        &route().replace(r#""host_header":"example.test""#, r#""path_begin":"/app""#),
    );
    let sni = RouteMatchInput::object()?.with(RouteMatchInput::SNI, "example.test")?;
    let create = CreateRoute::request(FRONT, BACK, &sni)?;
    let snapshot = routes("tcp", &[]);
    let cx = approved(review(&create, LbChange::Add).routes(&snapshot));
    let _ = cx.exchange(
        CreateRoute::request(FRONT, BACK, &sni)?,
        Method::Post,
        &format!("{BASE}/routes"),
        Some(&format!(
            r#"{{"frontend_id":"{FRONT}","backend_id":"{BACK}","match":{{"sni":"example.test"}}}}"#
        )),
        &route().replace("host_header", "sni"),
    );
    write(
        LbChange::Remove,
        || DeleteRoute::request(RULE),
        Method::Delete,
        &format!("routes/{RULE}"),
        None,
        "",
    )
}

#[test]
fn acl_subnets_require_network_bases_but_accept_bare_hosts() -> Result<()> {
    let allow = AclActionInput::object()?.with(AclActionInput::TYPE_, "allow")?;
    for subnet in ["10.0.0.1/0", "192.0.2.9/24", "2001:db8::1/64", "::1/0"] {
        let ips = [Some(subnet)];
        let predicate = AclMatchInput::object()?.with(AclMatchInput::IP_SUBNET, &ips)?;
        refused(
            CreateAcl::request(FRONT, "ops", &allow, &predicate, 1)?,
            LbChange::Add,
            ContractError::Value,
        );
    }
    let ips = [Some("10.0.0.1"), Some("2001:db8::/64"), Some("::1/128")];
    let predicate = AclMatchInput::object()?.with(AclMatchInput::IP_SUBNET, &ips)?;
    let req = CreateAcl::request(FRONT, "ops", &allow, &predicate, 1)?;
    let case = approved(review(&req, LbChange::Add));
    let _ = case.client::<CreateAcl>(&[]).prepare(&req, case.intent)?;
    let _ = zonal().exchange(
        GetAcl::request(ACL)?,
        Method::Get,
        &format!("{BASE}/acls/{ACL}"),
        None,
        &acl().replace("192.0.2.0/24", "192.0.2.9/24"),
    );
    Ok(())
}

#[test]
fn create_change_and_delete_acl() -> Result<()> {
    let allow = AclActionInput::object()?.with(AclActionInput::TYPE_, "allow")?;
    let predicate =
        AclMatchInput::object()?.with(AclMatchInput::IP_SUBNET, &[Some("192.0.2.0/24")])?;
    write(
        LbChange::Add,
        || CreateAcl::request(FRONT, "ops", &allow, &predicate, 1),
        Method::Post,
        &format!("frontends/{FRONT}/acls"),
        Some(
            r#"{"name":"ops","action":{"type":"allow"},"match":{"ip_subnet":["192.0.2.0/24"]},"index":1}"#,
        ),
        &acl(),
    )?;
    let redirect = AclActionRedirectInput::object()?
        .with(AclActionRedirectInput::TYPE_, "scheme")?
        .with(AclActionRedirectInput::TARGET, "https")?
        .with(AclActionRedirectInput::CODE, 308)?;
    let action = AclActionInput::object()?
        .with(AclActionInput::TYPE_, "redirect")?
        .with(AclActionInput::REDIRECT, &redirect)?;
    let http = AclMatchInput::object()?
        .with(AclMatchInput::HTTP_FILTER, "http_header_match")?
        .with(AclMatchInput::HTTP_FILTER_VALUE, &[Some("example.test")])?
        .with(AclMatchInput::HTTP_FILTER_OPTION, "Host")?;
    let a = r#"{"type":"redirect","redirect":{"type":"scheme","target":"https","code":308}}"#;
    let m = r#"{"http_filter":"http_header_match","http_filter_value":["example.test"],"http_filter_option":"Host"}"#;
    write(
        LbChange::Replace,
        || UpdateAcl::request(ACL, "ops", &action, &http, 1),
        Method::Put,
        &format!("acls/{ACL}"),
        Some(&format!(
            r#"{{"name":"ops","action":{a},"match":{m},"index":1}}"#
        )),
        &acl()
            .replace(r#"{"type":"allow"}"#, a)
            .replace(r#"{"ip_subnet":["192.0.2.0/24"]}"#, m),
    )?;
    write(
        LbChange::Remove,
        || DeleteAcl::request(ACL),
        Method::Delete,
        &format!("acls/{ACL}"),
        None,
        "",
    )
}

#[test]
fn replace_complete_acl_set_in_priority_order_or_clear_explicitly() -> Result<()> {
    let allow = AclActionInput::object()?.with(AclActionInput::TYPE_, "allow")?;
    let predicate =
        AclMatchInput::object()?.with(AclMatchInput::IP_SUBNET, &[Some("192.0.2.0/24")])?;
    let one = AclSpec::object("ops", &allow, 1)?.with(AclSpec::MATCH_, &predicate)?;
    let deny = AclActionInput::object()?.with(AclActionInput::TYPE_, "deny")?;
    let all = AclMatchInput::object()?.with(AclMatchInput::IP_SUBNET, &[Some("0.0.0.0/0")])?;
    let two = AclSpec::object("rest", &deny, 2)?.with(AclSpec::MATCH_, &all)?;
    let rules = [&one, &two];
    let other = acl()
        .replace(ACL, RULE)
        .replace("ops", "rest")
        .replace("allow", "deny")
        .replace("192.0.2.0/24", "0.0.0.0/0")
        .replace(r#""index":1"#, r#""index":2"#);
    let path = format!("frontends/{FRONT}/acls");
    write(
        LbChange::Replace,
        || SetAcls::request(FRONT, &rules),
        Method::Put,
        &path,
        Some(
            r#"{"acls":[{"name":"ops","action":{"type":"allow"},"match":{"ip_subnet":["192.0.2.0/24"]},"index":1},{"name":"rest","action":{"type":"deny"},"match":{"ip_subnet":["0.0.0.0/0"]},"index":2}]}"#,
        ),
        &format!(r#"{{"acls":[{other},{}],"total_count":2}}"#, acl()),
    )?;
    write(
        LbChange::Clear,
        || SetAcls::request(FRONT, &[]),
        Method::Put,
        &path,
        Some(r#"{"acls":[]}"#),
        r#"{"acls":[],"total_count":0}"#,
    )
}

#[test]
fn reject_ambiguous_routes_and_unobserved_replacements() -> Result<()> {
    let host = RouteMatchInput::object()?.with(RouteMatchInput::HOST_HEADER, "app.example.test")?;
    let subdomains = RouteMatchInput::object()?
        .with(RouteMatchInput::HOST_HEADER, "example.test")?
        .with(RouteMatchInput::MATCH_SUBDOMAINS, true)?;
    let equivalent =
        RouteMatchInput::object()?.with(RouteMatchInput::HOST_HEADER, "APP.example.test:443")?;
    let path = RouteMatchInput::object()?.with(RouteMatchInput::PATH_BEGIN, "/app")?;
    let prefix = RouteMatchInput::object()?.with(RouteMatchInput::PATH_BEGIN, "/")?;
    for (new, old) in [
        (&host, &subdomains),
        (&host, &equivalent),
        (&path, &host),
        (&path, &prefix),
    ] {
        let existing = [(ok(ResourceId::new(RULE)), old)];
        let snapshot = routes("http", &existing);
        let req = CreateRoute::request(FRONT, BACK, new)?;
        approved(review(&req, LbChange::Add).routes(&snapshot))
            .rejects(&req, ContractError::Combination);
    }
    let req = CreateRoute::request(FRONT, BACK, &host)?;
    let review_new = review(&req, LbChange::Add);
    approved(review_new).rejects(&req, ContractError::Intent);
    approved(review_new.routes(&routes("tcp", &[]))).rejects(&req, ContractError::Combination);
    let cross = LbRoutes {
        backend_lb: ok(ResourceId::new(NET)),
        ..routes("http", &[])
    };
    approved(review_new.routes(&cross)).rejects(&req, ContractError::Scope);
    let update = UpdateRoute::request(RULE, BACK, &host)?;
    approved(review(&update, LbChange::Replace).routes(&routes("http", &[])))
        .rejects(&update, ContractError::Scope);
    let multiple = host.with(RouteMatchInput::PATH_BEGIN, "/")?;
    let req = CreateRoute::request(FRONT, BACK, &multiple)?;
    approved(review(&req, LbChange::Add).routes(&routes("http", &[])))
        .rejects(&req, ContractError::Combination);
    Ok(())
}

#[test]
fn acl_priority_and_predicates_are_not_implicit() -> Result<()> {
    let action = AclActionInput::object()?.with(AclActionInput::TYPE_, "allow")?;
    let edge = AclMatchInput::object()?.with(AclMatchInput::IPS_EDGE_SERVICES, true)?;
    let spec = AclSpec::object("edge", &action, 1)?.with(AclSpec::MATCH_, &edge)?;
    refused(
        SetAcls::request(FRONT, &[&spec, &spec])?,
        LbChange::Replace,
        ContractError::Duplicate,
    );
    let empty = AclSpec::object("empty", &action, 0)?;
    refused(
        SetAcls::request(FRONT, &[&empty])?,
        LbChange::Replace,
        ContractError::Missing,
    );
    refused(
        CreateAcl::request(FRONT, "test", &action, &AclMatchInput::object()?, 0)?,
        LbChange::Add,
        ContractError::Combination,
    );
    let rule = AclMatchInput::object()?.with(AclMatchInput::IP_SUBNET, &[None])?;
    refused(
        CreateAcl::request(FRONT, "test", &action, &rule, 1)?,
        LbChange::Add,
        ContractError::Value,
    );
    let filter = AclMatchInput::object()?
        .with(AclMatchInput::HTTP_FILTER, "http_header_match")?
        .with(AclMatchInput::HTTP_FILTER_VALUE, &[Some("ok")])?
        .with(AclMatchInput::HTTP_FILTER_OPTION, "X-Header\r\nFake")?;
    refused(
        CreateAcl::request(FRONT, "test", &action, &filter, 1)?,
        LbChange::Add,
        ContractError::Value,
    );
    for (kind, target, code) in [
        ("scheme", "javascript", 301),
        ("location", "https://target.test/%0d", 301),
        ("location", "https://target.test/{{unknown}}", 301),
        ("scheme", "https", 200),
    ] {
        let redirect = AclActionRedirectInput::object()?
            .with(AclActionRedirectInput::TYPE_, kind)?
            .with(AclActionRedirectInput::TARGET, target)?
            .with(AclActionRedirectInput::CODE, code)?;
        let act = AclActionInput::object()?
            .with(AclActionInput::TYPE_, "redirect")?
            .with(AclActionInput::REDIRECT, &redirect)?;
        refused(
            CreateAcl::request(FRONT, "test", &act, &edge, 1)?,
            LbChange::Add,
            ContractError::Value,
        );
    }
    Ok(())
}
