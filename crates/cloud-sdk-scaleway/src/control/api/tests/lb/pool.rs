use super::*;

#[test]
fn backend_configuration_and_removal() -> Result<()> {
    let tcp = HealthCheckTcpConfigInput::object()?;
    let probe = HealthCheckInput::object()?
        .with(HealthCheckInput::PORT, 443)?
        .with(HealthCheckInput::CHECK_DELAY, 3000.0)?
        .with(HealthCheckInput::CHECK_TIMEOUT, 1000.0)?
        .with(HealthCheckInput::CHECK_MAX_RETRIES, 3)?
        .with(HealthCheckInput::TCP_CONFIG, &tcp)?;
    let wire = r#"{"port":443,"check_delay":3000,"check_timeout":1000,"check_max_retries":3,"tcp_config":{}}"#;
    write(
        LbChange::Add,
        || {
            CreateBackend::request(CreateBackendFields {
                lb_id: LB,
                name: "web",
                forward_protocol: "http",
                forward_port: 443,
                forward_port_algorithm: "roundrobin",
                sticky_sessions: "none",
                health_check: &probe,
                server_ip: &["2001:0db8::1", "192.0.2.1"],
            })?
            .with(CreateBackend::SSL_BRIDGING, true)
        },
        Method::Post,
        &format!("lbs/{LB}/backends"),
        Some(&format!(
            r#"{{"name":"web","forward_protocol":"http","forward_port":443,"forward_port_algorithm":"roundrobin","sticky_sessions":"none","health_check":{wire},"server_ip":["2001:0db8::1","192.0.2.1"],"ssl_bridging":true}}"#
        )),
        &backend().replace(
            r#""pool""#,
            &format!(r#""ssl_bridging":true,"health_check":{wire},"pool""#),
        ),
    )?;
    write(
        LbChange::Replace, || UpdateBackend::request(BACK,"web","http",443,"roundrobin","cookie")?
            .with(UpdateBackend::STICKY_SESSIONS_COOKIE_NAME, "BALANCE")?
            .with(UpdateBackend::PROXY_PROTOCOL,"proxy_protocol_v2"),
        Method::Put, &format!("backends/{BACK}"),
        Some(r#"{"name":"web","forward_protocol":"http","forward_port":443,"forward_port_algorithm":"roundrobin","sticky_sessions":"cookie","sticky_sessions_cookie_name":"BALANCE","proxy_protocol":"proxy_protocol_v2"}"#),
        &backend().replace(r#""none""#, r#""cookie","sticky_sessions_cookie_name":"BALANCE","proxy_protocol":"proxy_protocol_v2""#),
    )?;
    write(
        LbChange::Remove,
        || DeleteBackend::request(BACK),
        Method::Delete,
        &format!("backends/{BACK}"),
        None,
        "",
    )
}

fn health<'a>(
    build: impl Fn(Record<'a, UpdateHealthCheck>) -> Result<Record<'a, UpdateHealthCheck>>,
    config: &str,
) -> Result<()> {
    let wire = format!(
        r#"{{"port":8443,"check_delay":2000,"check_timeout":900,"check_max_retries":2,"check_send_proxy":false,{config},"transient_check_delay":"0.5s"}}"#
    );
    write(
        LbChange::Replace,
        || {
            build(UpdateHealthCheck::request(
                BACK, 8443, 2000.0, 900.0, 2, false,
            )?)?
            .with(UpdateHealthCheck::TRANSIENT_CHECK_DELAY, "0.5s")
        },
        Method::Put,
        &format!("backends/{BACK}/healthcheck"),
        Some(&wire),
        &wire,
    )
}

#[test]
fn every_health_check_protocol() -> Result<()> {
    let http = HealthCheckHttpConfigInput::object()?
        .with(HealthCheckHttpConfigInput::URI, "/health?live=1")?
        .with(HealthCheckHttpConfigInput::METHOD, "GET")?
        .with(HealthCheckHttpConfigInput::CODE, 200)?;
    let https = HealthCheckHttpsConfigInput::object()?
        .with(HealthCheckHttpsConfigInput::URI, "/health")?
        .with(HealthCheckHttpsConfigInput::METHOD, "HEAD")?
        .with(
            HealthCheckHttpsConfigInput::HOST_HEADER,
            "example.test:8443",
        )?
        .with(HealthCheckHttpsConfigInput::SNI, "example.test")?;
    health(
        |r| r.with(UpdateHealthCheck::HTTP_CONFIG, &http),
        r#""http_config":{"uri":"/health?live=1","method":"GET","code":200}"#,
    )?;
    health(
        |r| r.with(UpdateHealthCheck::HTTPS_CONFIG, &https),
        r#""https_config":{"uri":"/health","method":"HEAD","host_header":"example.test:8443","sni":"example.test"}"#,
    )?;
    let mysql =
        HealthCheckMysqlConfigInput::object()?.with(HealthCheckMysqlConfigInput::USER, "probe")?;
    let pg =
        HealthCheckPgsqlConfigInput::object()?.with(HealthCheckPgsqlConfigInput::USER, "probe")?;
    health(
        |r| r.with(UpdateHealthCheck::MYSQL_CONFIG, &mysql),
        r#""mysql_config":{"user":"probe"}"#,
    )?;
    health(
        |r| r.with(UpdateHealthCheck::PGSQL_CONFIG, &pg),
        r#""pgsql_config":{"user":"probe"}"#,
    )?;
    let tcp = HealthCheckTcpConfigInput::object()?;
    let ldap = HealthCheckLdapConfigInput::object()?;
    let redis = HealthCheckRedisConfigInput::object()?;
    health(
        |r| r.with(UpdateHealthCheck::TCP_CONFIG, &tcp),
        r#""tcp_config":{}"#,
    )?;
    health(
        |r| r.with(UpdateHealthCheck::LDAP_CONFIG, &ldap),
        r#""ldap_config":{}"#,
    )?;
    health(
        |r| r.with(UpdateHealthCheck::REDIS_CONFIG, &redis),
        r#""redis_config":{}"#,
    )
}

#[test]
fn server_membership_including_delete_body_and_explicit_clear() -> Result<()> {
    let path = format!("backends/{BACK}/servers");
    let body = Some(r#"{"server_ip":["192.0.2.1"]}"#);
    write(
        LbChange::Add,
        || AddBackendServers::request(BACK, &["192.0.2.1"]),
        Method::Post,
        &path,
        body,
        &backend(),
    )?;
    write(
        LbChange::Remove,
        || RemoveBackendServers::request(BACK, &["192.0.2.1"]),
        Method::Delete,
        &path,
        body,
        &backend().replace(r#""192.0.2.1","#, ""),
    )?;
    write(
        LbChange::Replace,
        || SetBackendServers::request(BACK, &["192.0.2.1"]),
        Method::Put,
        &path,
        body,
        &backend().replace(r#","2001:db8::1""#, ""),
    )?;
    write(
        LbChange::Clear,
        || SetBackendServers::request(BACK, &[]),
        Method::Put,
        &path,
        Some(r#"{"server_ip":[]}"#),
        &backend().replace(r#""192.0.2.1","2001:db8::1""#, ""),
    )
}

#[test]
fn listeners_with_certificate_ids_and_access_logs() -> Result<()> {
    write(
        LbChange::Add,
        || {
            CreateFrontend::request(LB, "web", 443, BACK)?
                .with(CreateFrontend::CERTIFICATE_IDS, &[CERT])?
                .with(CreateFrontend::ENABLE_HTTP3, true)
        },
        Method::Post,
        &format!("lbs/{LB}/frontends"),
        Some(&format!(
            r#"{{"name":"web","inbound_port":443,"backend_id":"{BACK}","certificate_ids":["{CERT}"],"enable_http3":true}}"#
        )),
        &frontend().replace(r#""inbound_port""#, r#""enable_http3":true,"inbound_port""#),
    )?;
    write(
        LbChange::Replace, || UpdateFrontend::request(FRONT,"web",443,BACK,false)?
            .with(UpdateFrontend::CERTIFICATE_IDS, &[CERT])?
            .with(UpdateFrontend::CONNECTION_RATE_LIMIT, 5)?
            .with(UpdateFrontend::ENABLE_ACCESS_LOGS, true),
        Method::Put, &format!("frontends/{FRONT}"),
        Some(&format!(r#"{{"name":"web","inbound_port":443,"backend_id":"{BACK}","certificate_ids":["{CERT}"],"enable_http3":false,"connection_rate_limit":5,"enable_access_logs":true}}"#)),
        &frontend().replace(r#""inbound_port""#, r#""enable_http3":false,"connection_rate_limit":5,"enable_access_logs":true,"inbound_port""#),
    )?;
    write(
        LbChange::Remove,
        || DeleteFrontend::request(FRONT),
        Method::Delete,
        &format!("frontends/{FRONT}"),
        None,
        "",
    )
}

#[test]
fn no_probe_request_injection_or_multiple_probe_types() -> Result<()> {
    for uri in [
        "https://example.test/ok",
        "//other.test/ok",
        "/a\r\nX:1",
        "/%0a",
        "/%250d",
        "/%zz",
        "/%",
        "/a\\b",
        "/test#fragment",
        "/ok HTTP/1.1",
    ] {
        let config = HealthCheckHttpConfigInput::object()?
            .with(HealthCheckHttpConfigInput::URI, uri)?
            .with(HealthCheckHttpConfigInput::METHOD, "GET")?;
        refused(
            UpdateHealthCheck::request(BACK, 80, 1000.0, 500.0, 2, false)?
                .with(UpdateHealthCheck::HTTP_CONFIG, &config)?,
            LbChange::Replace,
            ContractError::Value,
        );
    }
    for (method, host, code) in [
        ("POST", "example.test", 200),
        ("GET\r\nX", "example.test", 200),
        ("HEAD", "a:b@example.test", 200),
        ("GET", "example.test\r\nX", 200),
        ("GET", "example.test", 600),
    ] {
        let config = HealthCheckHttpsConfigInput::object()?
            .with(HealthCheckHttpsConfigInput::URI, "/")?
            .with(HealthCheckHttpsConfigInput::METHOD, method)?
            .with(HealthCheckHttpsConfigInput::HOST_HEADER, host)?
            .with(HealthCheckHttpsConfigInput::CODE, code)?;
        refused(
            UpdateHealthCheck::request(BACK, 443, 1000.0, 500.0, 2, false)?
                .with(UpdateHealthCheck::HTTPS_CONFIG, &config)?,
            LbChange::Replace,
            ContractError::Value,
        );
    }
    let tcp = HealthCheckTcpConfigInput::object()?;
    let ldap = HealthCheckLdapConfigInput::object()?;
    let check = UpdateHealthCheck::request(BACK, 443, 1000.0, 500.0, 2, false)?;
    refused(
        check
            .with(UpdateHealthCheck::TCP_CONFIG, &tcp)?
            .with(UpdateHealthCheck::LDAP_CONFIG, &ldap)?,
        LbChange::Replace,
        ContractError::Combination,
    );
    refused(
        UpdateHealthCheck::request(BACK, 443, 1000.0, 500.0, 2, false)?,
        LbChange::Replace,
        ContractError::Missing,
    );
    for (port, delay, retries) in [
        (0, 1.0, 1),
        (65_536, 1.0, 1),
        (443, f64::INFINITY, 1),
        (443, 0.0, 1),
        (443, 1.0, -1),
    ] {
        refused(
            UpdateHealthCheck::request(BACK, port, delay, 500.0, retries, false)?
                .with(UpdateHealthCheck::TCP_CONFIG, &tcp)?,
            LbChange::Replace,
            ContractError::Value,
        );
    }
    Ok(())
}

#[test]
fn reject_invalid_endpoints_and_pools() -> Result<()> {
    refused(
        CreateFrontend::request(LB, "web", 80, BACK)?.with(CreateFrontend::ENABLE_HTTP3, true)?,
        LbChange::Add,
        ContractError::Combination,
    );
    refused(
        CreateFrontend::request(LB, "web", 80, BACK)?
            .with(CreateFrontend::CERTIFICATE_ID, CERT)?
            .with(CreateFrontend::CERTIFICATE_IDS, &[CERT])?,
        LbChange::Add,
        ContractError::Combination,
    );
    refused(
        UpdateBackend::request(BACK, "web", "tcp", 443, "leastconn", "cookie")?,
        LbChange::Replace,
        ContractError::Combination,
    );
    refused(
        UpdateBackend::request(BACK, "web", "http", 443, "leastconn", "cookie")?,
        LbChange::Replace,
        ContractError::Missing,
    );
    refused(
        UpdateBackend::request(BACK, "web", "http", 443, "leastconn", "none")?
            .with(UpdateBackend::HOST, "http://bad.test")?,
        LbChange::Replace,
        ContractError::Value,
    );
    refused(
        UpdateBackend::request(BACK, "web", "tcp", 443, "first", "none")?
            .with(UpdateBackend::TIMEOUT_QUEUE, "-1s")?,
        LbChange::Replace,
        ContractError::Value,
    );
    refused(
        AddBackendServers::request(BACK, &[])?,
        LbChange::Add,
        ContractError::Missing,
    );
    refused(
        AddBackendServers::request(BACK, &["2001:0db8::1", "2001:db8::1"])?,
        LbChange::Add,
        ContractError::Duplicate,
    );
    refused(
        RemoveBackendServers::request(BACK, &["::1"])?,
        LbChange::Remove,
        ContractError::Value,
    );
    refused(
        SetBackendServers::request(BACK, &["192.0.2.1"; 257])?,
        LbChange::Replace,
        ContractError::Limit,
    );
    Ok(())
}
