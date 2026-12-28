use super::*;

// Keep the expected paths, JSON and IDs independent of the operation descriptors.
struct Stage<'a> {
    kind: &'a str,
    stage: EdgeStage<'a>,
    id: &'a str,
}

fn stage(id: &str, fields: &str) -> String {
    format!(r#"{{"id":"{id}","pipeline_id":"{PIPE}","status":"active",{fields}}}"#)
}

impl Stage<'_> {
    fn create<O: Operation>(
        &self,
        record: Record<'_, O>,
        config: EdgeConfig<'_>,
        body: &str,
        result: &str,
    ) {
        let _ = change(&EdgeChange::CreateStage(rid(PIPE), config)).exchange(
            record,
            Method::Post,
            &format!("{BASE}/pipelines/{PIPE}/{}-stages", self.kind),
            Some(body),
            result,
        );
    }

    fn reads<G: Operation, L: Operation>(
        &self,
        get: Record<'_, G>,
        list: Record<'_, L>,
        query: &str,
        result: &str,
    ) {
        let _ = read().exchange(get, Method::Get, &self.path(), None, result);
        let page = read().exchange(
            list,
            Method::Get,
            &format!("{BASE}/pipelines/{PIPE}/{}-stages{query}", self.kind),
            None,
            &format!(r#"{{"stages":[{result}],"total_count":1}}"#),
        );
        assert_eq!(page.page().map(Page::count), Some(1));
    }

    fn update<O: Operation>(
        &self,
        record: Record<'_, O>,
        config: EdgeConfig<'_>,
        body: &str,
        result: &str,
    ) {
        let _ = change(&EdgeChange::UpdateStage(rid(self.id), config)).exchange(
            record,
            Method::Patch,
            &self.path(),
            Some(body),
            result,
        );
    }

    fn delete<O: Operation>(&self, record: Record<'_, O>) {
        let _ = change(&EdgeChange::DeleteStage(self.stage)).exchange(
            record,
            Method::Delete,
            &self.path(),
            None,
            "",
        );
    }

    fn path(&self) -> String {
        format!("{BASE}/{}-stages/{}", self.kind, self.id)
    }
}

#[test]
fn backend_bucket_to_serverless_origin_with_explicit_pipeline() -> Result<()> {
    let cx = Stage {
        kind: "backend",
        stage: EdgeStage::Backend(rid(BACK)),
        id: BACK,
    };
    let bucket = ScalewayS3BackendConfigInput::object()?
        .with(ScalewayS3BackendConfigInput::BUCKET_NAME, "site-assets")?
        .with(ScalewayS3BackendConfigInput::BUCKET_REGION, "fr-par")?
        .with(ScalewayS3BackendConfigInput::IS_WEBSITE, true)?;
    let source = EdgeOrigin::Bucket(ok(BucketName::new("site-assets")), Region::FrPar, true);
    let fields =
        r#""scaleway_s3":{"bucket_name":"site-assets","bucket_region":"fr-par","is_website":true}"#;
    let result = stage(BACK, fields);
    cx.create(
        CreateBackendStage::request(PIPE)?.with(CreateBackendStage::SCALEWAY_S3, &bucket)?,
        EdgeConfig::Backend(source),
        &format!("{{{fields}}}"),
        &result,
    );
    cx.reads(
        GetBackendStage::request(BACK)?,
        ListBackendStages::request(PIPE)?
            .with(ListBackendStages::BUCKET_NAME, "site-assets")?
            .with(ListBackendStages::BUCKET_REGION, "fr-par")?,
        "?bucket_name=site-assets&bucket_region=fr-par",
        &result,
    );
    let _ = read().exchange(
        SearchBackendStages::request(PROJECT)?,
        Method::Get,
        &format!("{BASE}/search-backend-stages?project_id={PROJECT}"),
        None,
        &format!(r#"{{"stages":[{result}],"total_count":1}}"#),
    );
    let function = ScalewayServerlessFunctionBackendConfigInput::object("fr-par", OTHER)?;
    let updated =
        format!(r#""scaleway_serverless_function":{{"region":"fr-par","function_id":"{OTHER}"}}"#);
    let review = EdgeChange::UpdateBackendIn(
        rid(BACK),
        rid(PIPE),
        EdgeOrigin::Function(Region::FrPar, rid(OTHER)),
    );
    change(&review).rejects(
        &UpdateBackendStage::request(BACK, PIPE)?,
        ContractError::Missing,
    );
    let _ = change(&review).exchange(
        UpdateBackendStage::request(BACK, PIPE)?
            .with(UpdateBackendStage::SCALEWAY_SERVERLESS_FUNCTION, &function)?,
        Method::Patch,
        &cx.path(),
        Some(&format!(r#"{{{updated},"pipeline_id":"{PIPE}"}}"#)),
        &stage(BACK, &updated),
    );
    cx.delete(DeleteBackendStage::request(BACK)?);
    Ok(())
}

#[test]
fn cache_ttl_and_cookie_decisions() -> Result<()> {
    let cx = Stage {
        kind: "cache",
        stage: EdgeStage::Cache(rid(CACHE)),
        id: CACHE,
    };
    let fields =
        format!(r#""fallback_ttl":"60s","include_cookies":false,"route_stage_id":"{ROUTE}""#);
    let response = stage(CACHE, &fields);
    cx.create(
        CreateCacheStage::request(PIPE, "60s")?
            .with(CreateCacheStage::INCLUDE_COOKIES, false)?
            .with(CreateCacheStage::ROUTE_STAGE_ID, ROUTE)?,
        EdgeConfig::Cache {
            next: Some(EdgeStage::Route(rid(ROUTE))),
            ttl: Some("60s"),
            cookies: Some(false),
        },
        &format!("{{{fields}}}"),
        &response,
    );
    cx.reads(
        GetCacheStage::request(CACHE)?,
        ListCacheStages::request(PIPE)?.with(ListCacheStages::PAGE_SIZE, 1)?,
        "?page_size=1",
        &response,
    );
    cx.update(
        UpdateCacheStage::request(CACHE)?.with(UpdateCacheStage::INCLUDE_COOKIES, true)?,
        EdgeConfig::Cache {
            next: None,
            ttl: None,
            cookies: Some(true),
        },
        r#"{"include_cookies":true}"#,
        &response.replace("false", "true"),
    );
    cx.delete(DeleteCacheStage::request(CACHE)?);
    Ok(())
}

#[test]
fn dns_authorized_custom_domain_and_wildcard() -> Result<()> {
    let cx = Stage {
        kind: "dns",
        stage: EdgeStage::Dns(rid(DNS)),
        id: DNS,
    };
    let fields = format!(r#""fqdns":["{HOST}"],"tls_stage_id":"{TLS}","wildcard_domain":true"#);
    let response = stage(DNS, &fields);
    cx.create(
        CreateDNSStage::request(PIPE)?
            .with(CreateDNSStage::FQDNS, &[HOST])?
            .with(CreateDNSStage::TLS_STAGE_ID, TLS)?
            .with(CreateDNSStage::WILDCARD_DOMAIN, true)?,
        EdgeConfig::Dns {
            next: Some(EdgeStage::Tls(rid(TLS))),
            fqdn: Some(HOST),
            wildcard: Some(true),
        },
        &format!("{{{fields}}}"),
        &response,
    );
    cx.reads(
        GetDNSStage::request(DNS)?,
        ListDNSStages::request(PIPE)?.with(ListDNSStages::FQDN, HOST)?,
        &format!("?fqdn={HOST}"),
        &response,
    );
    cx.update(
        UpdateDNSStage::request(DNS)?.with(UpdateDNSStage::WILDCARD_DOMAIN, false)?,
        EdgeConfig::Dns {
            next: None,
            fqdn: None,
            wildcard: Some(false),
        },
        r#"{"wildcard_domain":false}"#,
        &response.replace("true", "false"),
    );
    cx.delete(DeleteDNSStage::request(DNS)?);
    Ok(())
}

#[test]
fn managed_tls_and_explicit_certificate_rotation() -> Result<()> {
    let cx = Stage {
        kind: "tls",
        stage: EdgeStage::Tls(rid(TLS)),
        id: TLS,
    };
    let fields = format!(r#""managed_certificate":true,"cache_stage_id":"{CACHE}""#);
    cx.create(
        CreateTLSStage::request(PIPE)?
            .with(CreateTLSStage::MANAGED_CERTIFICATE, true)?
            .with(CreateTLSStage::CACHE_STAGE_ID, CACHE)?,
        EdgeConfig::Tls {
            next: Some(EdgeStage::Cache(rid(CACHE))),
            certificate: Some(EdgeCertificate::Managed),
        },
        &format!("{{{fields}}}"),
        &stage(TLS, &fields),
    );
    let entry = TLSSecretInput::object(OTHER, "fr-par")?;
    let entries = [&entry];
    let inputs = TLSSecretsConfig::object()?.with(TLSSecretsConfig::TLS_SECRETS, &entries)?;
    let secrets = format!(r#"[{{"secret_id":"{OTHER}","region":"fr-par"}}]"#);
    let rotated = stage(
        TLS,
        &format!(r#""managed_certificate":false,"cache_stage_id":"{CACHE}","secrets":{secrets}"#),
    );
    cx.update(
        UpdateTLSStage::request(TLS)?
            .with(UpdateTLSStage::TLS_SECRETS_CONFIG, &inputs)?
            .with(UpdateTLSStage::MANAGED_CERTIFICATE, false)?,
        EdgeConfig::Tls {
            next: None,
            certificate: Some(EdgeCertificate::Secrets(&[(rid(OTHER), Region::FrPar)])),
        },
        &format!(
            r#"{{"tls_secrets_config":{{"tls_secrets":{secrets}}},"managed_certificate":false}}"#
        ),
        &rotated,
    );
    cx.reads(
        GetTLSStage::request(TLS)?,
        ListTLSStages::request(PIPE)?
            .with(ListTLSStages::SECRET_ID, OTHER)?
            .with(ListTLSStages::SECRET_REGION, "fr-par")?,
        &format!("?secret_id={OTHER}&secret_region=fr-par"),
        &rotated,
    );
    cx.delete(DeleteTLSStage::request(TLS)?);
    Ok(())
}

#[test]
fn route_defaults_remain_independent_of_rules() -> Result<()> {
    let cx = Stage {
        kind: "route",
        stage: EdgeStage::Route(rid(ROUTE)),
        id: ROUTE,
    };
    let fields = format!(r#""backend_stage_id":"{BACK}""#);
    let response = stage(ROUTE, &fields);
    cx.create(
        CreateRouteStage::request(PIPE)?.with(CreateRouteStage::BACKEND_STAGE_ID, BACK)?,
        EdgeConfig::Route(EdgeStage::Backend(rid(BACK))),
        &format!("{{{fields}}}"),
        &response,
    );
    cx.reads(
        GetRouteStage::request(ROUTE)?,
        ListRouteStages::request(PIPE)?,
        "",
        &response,
    );
    let updated = format!(r#""waf_stage_id":"{WAF}""#);
    cx.update(
        UpdateRouteStage::request(ROUTE)?.with(UpdateRouteStage::WAF_STAGE_ID, WAF)?,
        EdgeConfig::Route(EdgeStage::Waf(rid(WAF))),
        &format!("{{{updated}}}"),
        &stage(ROUTE, &updated),
    );
    cx.delete(DeleteRouteStage::request(ROUTE)?);
    Ok(())
}

#[test]
fn waf_mode_level_and_reviewed_exclusions() -> Result<()> {
    let cx = Stage {
        kind: "waf",
        stage: EdgeStage::Waf(rid(WAF)),
        id: WAF,
    };
    let fields = format!(r#""mode":"enable","paranoia_level":2,"backend_stage_id":"{BACK}""#);
    let response = stage(WAF, &fields);
    cx.create(
        CreateWafStage::request(PIPE, "enable", 2, BACK)?,
        EdgeConfig::Waf {
            backend: Some(rid(BACK)),
            mode: Some("enable"),
            level: Some(2),
            exclusions: None,
        },
        &format!("{{{fields}}}"),
        &response,
    );
    cx.reads(
        GetWafStage::request(WAF)?,
        ListWafStages::request(PIPE)?,
        "",
        &response,
    );
    let rule = WafExclusionRuleInput::object()?.with(WafExclusionRuleInput::RULE_ID, 123456)?;
    let rules = [&rule];
    let wrapper = WafExclusionRules::object()?.with(WafExclusionRules::RULES, &rules)?;
    let updated = stage(
        WAF,
        &format!(r#"{fields},"exclusion_rules":[{{"rule_id":123456}}]"#),
    );
    cx.update(
        UpdateWafStage::request(WAF)?.with(UpdateWafStage::EXCLUSION_RULES, &wrapper)?,
        EdgeConfig::Waf {
            backend: None,
            mode: None,
            level: None,
            exclusions: Some(&[123456]),
        },
        r#"{"exclusion_rules":{"rules":[{"rule_id":123456}]}}"#,
        &updated,
    );
    let _ = read().exchange(
        SearchWafStages::request(PROJECT)?,
        Method::Get,
        &format!("{BASE}/search-waf-stages?project_id={PROJECT}"),
        None,
        &format!(r#"{{"stages":[{updated}],"total_count":1}}"#),
    );
    cx.delete(DeleteWafStage::request(WAF)?);
    Ok(())
}

#[test]
fn explicit_balancer_host_and_serverless_container_are_data_only() -> Result<()> {
    let cx = Stage {
        kind: "backend",
        stage: EdgeStage::Backend(rid(BACK)),
        id: BACK,
    };
    let lb = ScalewayLbInput::object(OTHER, "fr-par-1", FRONT)?
        .with(ScalewayLbInput::IS_SSL, true)?
        .with(ScalewayLbInput::DOMAIN_NAME, HOST)?
        .with(ScalewayLbInput::HAS_WEBSOCKET, false)?;
    let lbs = [&lb];
    let cfg = ScalewayLbBackendConfigInput::object()?
        .with(ScalewayLbBackendConfigInput::LBS, &lbs)?
        .with(ScalewayLbBackendConfigInput::HEALTH_CHECK_MODE, "http")?;
    let choice = [EdgeBalancer {
        id: rid(OTHER),
        zone: ok(Zone::parse("fr-par-1")),
        frontend: rid(FRONT),
        tls: true,
        domain: Some(HOST),
        websocket: false,
        network: None,
    }];
    let front = format!(
        r#"{{"id":"{OTHER}","zone":"fr-par-1","frontend_id":"{FRONT}","is_ssl":true,"domain_name":"{HOST}","has_websocket":false}}"#
    );
    let fields = format!(r#""scaleway_lb":{{"lbs":[{front}],"health_check_mode":"http"}}"#);
    cx.create(
        CreateBackendStage::request(PIPE)?.with(CreateBackendStage::SCALEWAY_LB, &cfg)?,
        EdgeConfig::Backend(EdgeOrigin::Balancers(&choice, true)),
        &format!("{{{fields}}}"),
        &stage(BACK, &fields),
    );
    let input = ScalewayServerlessContainerBackendConfigInput::object("fr-par", OTHER)?;
    let fields = format!(
        r#""scaleway_serverless_container":{{"region":"fr-par","container_id":"{OTHER}"}}"#
    );
    cx.create(
        CreateBackendStage::request(PIPE)?
            .with(CreateBackendStage::SCALEWAY_SERVERLESS_CONTAINER, &input)?,
        EdgeConfig::Backend(EdgeOrigin::Container(Region::FrPar, rid(OTHER))),
        &format!("{{{fields}}}"),
        &stage(BACK, &fields),
    );
    Ok(())
}
