use super::*;
use ContractError::{
    Combination, Duplicate, Intent as Denied, Limit, Missing, Scope, Value as Invalid,
};

#[test]
fn decisions_do_not_survive_scope_action_or_product_changes() -> Result<()> {
    let update = UpdatePipeline::request(PIPE)?.with(UpdatePipeline::NAME, "new")?;
    let selected = EdgeChange::UpdatePipeline(rid(PIPE));
    let wrong = EdgeChange::DeletePipeline(rid(PIPE));
    let actual = change(&selected);
    read().rejects(&update, Denied);
    change(&wrong).rejects(&update, Denied);
    change(&EdgeChange::UpdatePipeline(rid(OTHER))).rejects(&update, Denied);
    Case {
        intent: actual.intent.accept_contract(),
        ..actual
    }
    .rejects(&update, Denied);
    Case {
        intent: actual.intent.edge(ok(ProjectId::new(PROJECT)), &wrong),
        ..actual
    }
    .rejects(&update, Denied);
    Case {
        intent: actual.intent.edge(ok(ProjectId::new(OTHER)), &selected),
        ..actual
    }
    .rejects(&update, Scope);
    actual.rejects(&UpdatePipeline::request(PIPE)?, Missing);
    actual.rejects(
        &UpdatePipeline::request(PIPE)?.with(UpdatePipeline::NAME, "x\ry")?,
        Invalid,
    );
    read().rejects(&GetPipeline::request("not-an-id")?, Invalid);
    read().rejects(&ListPipelines::request()?, Missing);
    read().rejects(
        &ListPipelines::request()?.with(ListPipelines::PROJECT_ID, OTHER)?,
        Scope,
    );
    read().rejects(
        &ListPipelines::request()?
            .with(ListPipelines::PROJECT_ID, PROJECT)?
            .with(ListPipelines::PAGE_SIZE, 101)?,
        Limit,
    );
    read().rejects(
        &ListTLSStages::request(PIPE)?.with(ListTLSStages::PAGE, 0)?,
        Invalid,
    );
    read().rejects(
        &ListTLSStages::request(PIPE)?.with(ListTLSStages::SECRET_REGION, "other")?,
        Invalid,
    );
    public().rejects(&GetPipeline::request(PIPE)?, Scope);
    let plain = Case {
        account: project(),
        ..Case::default()
    };
    plain.rejects(&GetBilling::request(PROJECT)?, Denied);
    plain.rejects(&GetBackendStage::request(BACK)?, Denied);
    plain.rejects(&ListTLSStages::request(PIPE)?, Denied);
    Case {
        intent: Intent::default().sensitive(),
        ..plain
    }
    .rejects(&ListVPCEndpoints::request()?, Denied);
    change(&EdgeChange::SelectPlan("unknown_name"))
        .rejects(&SelectPlan::request(PROJECT, "unknown_name")?, Invalid);
    Ok(())
}

#[test]
fn domain_and_origin_header_boundaries() -> Result<()> {
    for bad in [
        "127.0.0.1",
        "169.254.169.254",
        "[::1]",
        "metadata.internal",
        "localhost",
        "bad.example.com\r\nX-Test: a",
        "https://site.example.com",
        "user@static.example.com",
        "static.example.com:443",
        "*.example.com",
        "bad..example.com",
        "Trailing.example.com",
        "site.example.com.",
    ] {
        read().rejects(
            &ListDNSStages::request(PIPE)?.with(ListDNSStages::FQDN, bad)?,
            Invalid,
        );
    }
    let bad = "site.example.com\ninvalid";
    let front = ScalewayLbInput::object(OTHER, "fr-par-1", FRONT)?
        .with(ScalewayLbInput::DOMAIN_NAME, bad)?;
    let fronts = [&front];
    let config =
        ScalewayLbBackendConfigInput::object()?.with(ScalewayLbBackendConfigInput::LBS, &fronts)?;
    let choice = [EdgeBalancer {
        id: rid(OTHER),
        zone: ok(Zone::parse("fr-par-1")),
        frontend: rid(FRONT),
        tls: false,
        domain: Some(bad),
        websocket: false,
        network: None,
    }];
    let approval = EdgeChange::CreateStage(
        rid(PIPE),
        EdgeConfig::Backend(EdgeOrigin::Balancers(&choice, false)),
    );
    change(&approval).rejects(
        &CreateBackendStage::request(PIPE)?.with(CreateBackendStage::SCALEWAY_LB, &config)?,
        Invalid,
    );
    read().rejects(
        &ListBackendStages::request(PIPE)?
            .with(ListBackendStages::BUCKET_NAME, "https://other.example.com")?,
        Invalid,
    );
    read().rejects(
        &ListBackendStages::request(PIPE)?
            .with(ListBackendStages::LB_ID, OTHER)?
            .with(ListBackendStages::BUCKET_REGION, "fr-par")?,
        Combination,
    );
    change(&EdgeChange::CheckDomain(HOST, HOST))
        .rejects(&CheckDomain::request(PROJECT, HOST, HOST)?, Combination);
    Ok(())
}

#[test]
fn no_cache_cookie_wildcard_or_waf_change_without_alignment() -> Result<()> {
    for ttl in ["0s", "-1s", "31536000.1s", "60", "61m"] {
        let config = EdgeConfig::Cache {
            next: Some(EdgeStage::Backend(rid(BACK))),
            ttl: Some(ttl),
            cookies: None,
        };
        change(&EdgeChange::CreateStage(rid(PIPE), config)).rejects(
            &CreateCacheStage::request(PIPE, ttl)?
                .with(CreateCacheStage::BACKEND_STAGE_ID, BACK)?,
            Invalid,
        );
    }
    let cookie = EdgeConfig::Cache {
        next: None,
        ttl: None,
        cookies: Some(false),
    };
    change(&EdgeChange::UpdateStage(rid(CACHE), cookie)).rejects(
        &UpdateCacheStage::request(CACHE)?.with(UpdateCacheStage::INCLUDE_COOKIES, true)?,
        Denied,
    );
    let route = EdgeConfig::Route(EdgeStage::Backend(rid(ROUTE)));
    change(&EdgeChange::UpdateStage(rid(ROUTE), route)).rejects(
        &UpdateRouteStage::request(ROUTE)?.with(UpdateRouteStage::BACKEND_STAGE_ID, ROUTE)?,
        Combination,
    );
    change(&EdgeChange::DeleteStage(EdgeStage::Route(rid(ROUTE))))
        .rejects(&DeleteTLSStage::request(ROUTE)?, Denied);
    let config = EdgeConfig::Dns {
        next: Some(EdgeStage::Backend(rid(BACK))),
        fqdn: Some(HOST),
        wildcard: Some(true),
    };
    change(&EdgeChange::CreateStage(rid(PIPE), config)).rejects(
        &CreateDNSStage::request(PIPE)?
            .with(CreateDNSStage::BACKEND_STAGE_ID, BACK)?
            .with(CreateDNSStage::FQDNS, &[HOST])?
            .with(CreateDNSStage::WILDCARD_DOMAIN, true)?,
        Combination,
    );
    let config = EdgeConfig::Waf {
        backend: Some(rid(BACK)),
        mode: Some("enable"),
        level: Some(2),
        exclusions: None,
    };
    let create = EdgeChange::CreateStage(rid(PIPE), config);
    change(&create).rejects(&CreateWafStage::request(PIPE, "disable", 2, BACK)?, Denied);
    change(&create).rejects(&CreateWafStage::request(PIPE, "enable", 5, BACK)?, Invalid);
    let same = SetHeadStageRequestSwapHeadStage::object()?
        .with(SetHeadStageRequestSwapHeadStage::NEW_STAGE_ID, DNS)?
        .with(SetHeadStageRequestSwapHeadStage::CURRENT_STAGE_ID, DNS)?;
    change(&EdgeChange::SwapHead(rid(PIPE), rid(DNS), rid(DNS))).rejects(
        &SetHeadStage::request(PIPE)?.with(SetHeadStage::SWAP_HEAD_STAGE, &same)?,
        Combination,
    );
    Ok(())
}

#[test]
fn targeting_one_asset_never_grants_full_purge_or_endpoint_removal() -> Result<()> {
    for bad in [
        "http://static.example.com/a",
        "//site.example.com/file",
        "/../file",
        "https://user@site.example.com/file",
        "https://127.0.0.1/a",
        "/file%2Fname",
        "/*",
        "/a\nb",
    ] {
        let assets = [bad];
        change(&EdgeChange::PurgeAssets(rid(PIPE), &assets)).rejects(
            &CreatePurgeRequest::request(PIPE)?.with(CreatePurgeRequest::ASSETS, &assets)?,
            Invalid,
        );
    }
    let review = EdgeChange::PurgeAssets(rid(PIPE), &["/only"]);
    let cx = change(&review);
    cx.rejects(
        &CreatePurgeRequest::request(PIPE)?.with(CreatePurgeRequest::ASSETS, &["/other"])?,
        Denied,
    );
    cx.rejects(
        &CreatePurgeRequest::request(PIPE)?
            .with(CreatePurgeRequest::ASSETS, &["/only", "/only"])?,
        Duplicate,
    );
    cx.rejects(
        &CreatePurgeRequest::request(PIPE)?.with(CreatePurgeRequest::ASSETS, &["/only"; 257])?,
        Limit,
    );
    cx.rejects(
        &CreatePurgeRequest::request(PIPE)?.with(CreatePurgeRequest::ALL, true)?,
        Missing,
    );
    change(&EdgeChange::PurgeAll(rid(PIPE))).rejects(
        &CreatePurgeRequest::request(PIPE)?.with(CreatePurgeRequest::ALL, false)?,
        Denied,
    );
    change(&EdgeChange::PurgeAll(rid(OTHER))).rejects(
        &CreatePurgeRequest::request(PIPE)?.with(CreatePurgeRequest::ALL, true)?,
        Denied,
    );
    change(&EdgeChange::SetEndpoints(rid(PIPE), &[]))
        .rejects(&SetPipelineVPCEndpoints::request(PIPE, &[])?, Combination);
    change(&EdgeChange::SetEndpoints(rid(PIPE), &[rid(OTHER)])).rejects(
        &SetPipelineVPCEndpoints::request(PIPE, &[OTHER, OTHER])?,
        Duplicate,
    );
    Ok(())
}

#[test]
fn certificate_review_is_scoped_and_plaintext_is_not_debug_output() -> Result<()> {
    let choice = EdgeChange::CheckInlinePem(HOST);
    let inspect = change(&choice);
    let request = CheckPEMChain::request(PROJECT, HOST)?;
    inspect.rejects(&request, Combination);
    for bad in [
        "not-a-certificate",
        "https://static.example.com/chain",
        "-----BEGIN CERTIFICATE-----\nbm90LWRlcg==\n-----END CERTIFICATE-----",
        "-----BEGIN CERTIFICATE-----\n!!\n-----END CERTIFICATE-----",
    ] {
        inspect.rejects(
            &CheckPEMChain::request(PROJECT, HOST)?.with(CheckPEMChain::RAW, bad)?,
            Invalid,
        );
    }
    let oversized = "a".repeat(65_537);
    inspect.rejects(
        &CheckPEMChain::request(PROJECT, HOST)?.with(CheckPEMChain::RAW, &oversized)?,
        Limit,
    );
    // Inert sequence envelope, no certificate or usable material.
    let mut der = alloc::vec![0x30, 0x81, 0x80, 0x30];
    der.resize(131, 0);
    let mut bytes = alloc::vec![0;ok(base64_ng::STANDARD.encoded_len(der.len()))];
    let _ = ok(base64_ng::STANDARD.encode_slice(&der, &mut bytes));
    let payload = ok(String::from_utf8(bytes));
    let inline = format!("-----BEGIN CERTIFICATE-----\n{payload}\n-----END CERTIFICATE-----");
    let raw = CheckPEMChain::request(PROJECT, HOST)?.with(CheckPEMChain::RAW, &inline)?;
    assert!(!format!("{raw:?}").contains(&payload));
    let unconfirmed = Intent::default()
        .experimental()
        .edge(ok(ProjectId::new(PROJECT)), &choice);
    Case {
        intent: unconfirmed,
        ..inspect
    }
    .rejects(&raw, Denied);
    let _=inspect.exchange(raw,Method::Post,&format!("{BASE}/check-pem-chain"),
        Some(&format!(r#"{{"project_id":"{PROJECT}","fqdn":"{HOST}","raw":"-----BEGIN CERTIFICATE-----\n{payload}\n-----END CERTIFICATE-----"}}"#)),
        r#"{"is_valid":false}"#);
    let secret = TLSSecretInput::object(OTHER, "fr-par")?;
    let tls = EdgeConfig::Tls {
        next: Some(EdgeStage::Cache(rid(CACHE))),
        certificate: Some(EdgeCertificate::Managed),
    };
    change(&EdgeChange::CreateStage(rid(PIPE), tls)).rejects(
        &CreateTLSStage::request(PIPE)?
            .with(CreateTLSStage::CACHE_STAGE_ID, CACHE)?
            .with(CreateTLSStage::MANAGED_CERTIFICATE, true)?
            .with(CreateTLSStage::SECRETS, &[&secret])?,
        Combination,
    );
    Ok(())
}

#[test]
fn rule_authority_includes_anchor_order_and_filters() -> Result<()> {
    let all = RuleHttpMatchInput::object()?;
    let one = SetRouteRulesRequestRouteRule::object()?
        .with(SetRouteRulesRequestRouteRule::RULE_HTTP_MATCH, &all)?
        .with(SetRouteRulesRequestRouteRule::BACKEND_STAGE_ID, BACK)?;
    let rule = EdgeRule {
        methods: &[],
        path: None,
        host: None,
        next: EdgeStage::Backend(rid(BACK)),
    };
    let first = EdgeRule {
        methods: &["get"],
        ..rule
    };
    change(&EdgeChange::AddRules(
        rid(ROUTE),
        EdgePosition::Before(1),
        &[rule],
    ))
    .rejects(&AddRouteRules::request(ROUTE, &[&one])?, Combination);
    change(&EdgeChange::AddRules(
        rid(ROUTE),
        EdgePosition::Before(1),
        &[rule],
    ))
    .rejects(
        &AddRouteRules::request(ROUTE, &[&one])?.with(AddRouteRules::AFTER_POSITION, 1)?,
        Denied,
    );
    change(&EdgeChange::ReplaceRules(rid(ROUTE), &[first]))
        .rejects(&SetRouteRules::request(ROUTE, &[&one])?, Denied);
    change(&EdgeChange::ReplaceRules(rid(ROUTE), &[rule, rule]))
        .rejects(&SetRouteRules::request(ROUTE, &[&one, &one])?, Combination);
    change(&EdgeChange::ReplaceRules(rid(ROUTE), &[]))
        .rejects(&SetRouteRules::request(ROUTE, &[])?, Limit);
    change(&EdgeChange::ClearRules(rid(ROUTE)))
        .rejects(&SetRouteRules::request(ROUTE, &[&one])?, Denied);
    Ok(())
}
