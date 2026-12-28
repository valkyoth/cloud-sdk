use super::*;

#[test]
fn publish_swap_and_remove_one_head() -> Result<()> {
    let path = format!("{BASE}/pipelines/{PIPE}/set-head-stage");
    let added = SetHeadStageRequestAddNewHeadStage::object()?
        .with(SetHeadStageRequestAddNewHeadStage::NEW_STAGE_ID, DNS)?;
    let _ = change(&EdgeChange::AddHead(rid(PIPE), rid(DNS))).exchange(
        SetHeadStage::request(PIPE)?.with(SetHeadStage::ADD_NEW_HEAD_STAGE, &added)?,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"add_new_head_stage":{{"new_stage_id":"{DNS}"}}}}"#
        )),
        &format!(r#"{{"head_stage":{{"dns_stage_id":"{DNS}"}}}}"#),
    );
    let swap = SetHeadStageRequestSwapHeadStage::object()?
        .with(SetHeadStageRequestSwapHeadStage::CURRENT_STAGE_ID, DNS)?
        .with(SetHeadStageRequestSwapHeadStage::NEW_STAGE_ID, OTHER)?;
    let changed = format!(r#"{{"head_stage":{{"dns_stage_id":"{OTHER}"}}}}"#);
    let _ = change(&EdgeChange::SwapHead(rid(PIPE), rid(DNS), rid(OTHER))).exchange(
        SetHeadStage::request(PIPE)?.with(SetHeadStage::SWAP_HEAD_STAGE, &swap)?,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"swap_head_stage":{{"new_stage_id":"{OTHER}","current_stage_id":"{DNS}"}}}}"#
        )),
        &changed,
    );
    let _ = read().exchange(
        ListHeadStages::request(PIPE)?,
        Method::Get,
        &format!("{BASE}/pipelines/{PIPE}/head-stages"),
        None,
        &format!(r#"{{"head_stages":[{{"dns_stage_id":"{OTHER}"}}],"total_count":1}}"#),
    );
    let removed = SetHeadStageRequestRemoveHeadStage::object()?
        .with(SetHeadStageRequestRemoveHeadStage::REMOVE_STAGE_ID, OTHER)?;
    let _ = change(&EdgeChange::RemoveHead(rid(PIPE), rid(OTHER))).exchange(
        SetHeadStage::request(PIPE)?.with(SetHeadStage::REMOVE_HEAD_STAGE, &removed)?,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"remove_head_stage":{{"remove_stage_id":"{OTHER}"}}}}"#
        )),
        &changed,
    );
    Ok(())
}

#[test]
fn ordered_filters_replacement_addition_listing_search_and_clear() -> Result<()> {
    let path = format!("{BASE}/route-stages/{ROUTE}/route-rules");
    let filter = RuleHttpMatchPathFilterInput::object()?
        .with(RuleHttpMatchPathFilterInput::PATH_FILTER_TYPE, "regex")?
        .with(RuleHttpMatchPathFilterInput::VALUE, "^/images/")?;
    let host = RuleHttpMatchHostFilterInput::object()?
        .with(RuleHttpMatchHostFilterInput::HOST_FILTER_TYPE, "regex")?
        .with(RuleHttpMatchHostFilterInput::VALUE, "^static[.]")?;
    let condition = RuleHttpMatchInput::object()?
        .with(RuleHttpMatchInput::METHOD_FILTERS, &["get"])?
        .with(RuleHttpMatchInput::PATH_FILTER, &filter)?
        .with(RuleHttpMatchInput::HOST_FILTER, &host)?;
    let rule = SetRouteRulesRequestRouteRule::object()?
        .with(SetRouteRulesRequestRouteRule::RULE_HTTP_MATCH, &condition)?
        .with(SetRouteRulesRequestRouteRule::WAF_STAGE_ID, WAF)?;
    let review = [EdgeRule {
        methods: &["get"],
        path: Some("^/images/"),
        host: Some("^static[.]"),
        next: EdgeStage::Waf(rid(WAF)),
    }];
    let condition = r#"{"method_filters":["get"],"path_filter":{"path_filter_type":"regex","value":"^/images/"},"host_filter":{"host_filter_type":"regex","value":"^static[.]"}}"#;
    let fields = format!(r#""rule_http_match":{condition},"waf_stage_id":"{WAF}""#);
    let reply = format!(r#""route_rules":[{{{fields},"position":1,"route_stage_id":"{ROUTE}"}}]"#);
    let response = format!("{{{reply}}}");
    let _ = change(&EdgeChange::ReplaceRules(rid(ROUTE), &review)).exchange(
        SetRouteRules::request(ROUTE, &[&rule])?,
        Method::Put,
        &path,
        Some(&format!(r#"{{"route_rules":[{{{fields}}}]}}"#)),
        &response,
    );
    let _ = change(&EdgeChange::AddRules(
        rid(ROUTE),
        EdgePosition::After(0),
        &review,
    ))
    .exchange(
        AddRouteRules::request(ROUTE, &[&rule])?.with(AddRouteRules::AFTER_POSITION, 0)?,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"route_rules":[{{{fields}}}],"after_position":0}}"#
        )),
        &response,
    );
    let list = format!(r#"{{{reply},"total_count":1}}"#);
    let _ = read().exchange(
        ListRouteRules::request(ROUTE)?,
        Method::Get,
        &path,
        None,
        &list,
    );
    let other = format!(
        r#"{{"rule_http_match":{{}},"backend_stage_id":"{BACK}","position":0,"route_stage_id":"{ROUTE}"}}"#
    );
    let selected = format!(r#"{{{fields},"position":1,"route_stage_id":"{ROUTE}"}}"#);
    let _ = read().exchange(
        SearchRouteRules::request()?
            .with(SearchRouteRules::PROJECT_ID, PROJECT)?
            .with(SearchRouteRules::ORDER_BY, "created_at_desc")?,
        Method::Get,
        &format!("{BASE}/search-route-rules?order_by=created_at_desc&project_id={PROJECT}"),
        None,
        &format!(r#"{{"route_rules":[{selected},{other}],"total_count":2}}"#),
    );
    let _ = change(&EdgeChange::AddRules(
        rid(ROUTE),
        EdgePosition::Before(1),
        &review,
    ))
    .exchange(
        AddRouteRules::request(ROUTE, &[&rule])?.with(AddRouteRules::BEFORE_POSITION, 1)?,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"route_rules":[{{{fields}}}],"before_position":1}}"#
        )),
        &format!(r#"{{"route_rules":[{other},{selected}]}}"#),
    );
    let _ = change(&EdgeChange::ClearRules(rid(ROUTE))).exchange(
        SetRouteRules::request(ROUTE, &[])?,
        Method::Put,
        &path,
        Some(r#"{"route_rules":[]}"#),
        r#"{"route_rules":[]}"#,
    );
    Ok(())
}

#[test]
fn purge_intent_and_progress_are_pipeline_bound() -> Result<()> {
    let path = format!("{BASE}/purge-requests");
    let assets = ["/images/a.png", "https://static.example.com/b.css"];
    let targets = r#"["/images/a.png","https://static.example.com/b.css"]"#;
    let pending = format!(
        r#"{{"id":"{OTHER}","pipeline_id":"{PIPE}","status":"pending","assets":{targets}}}"#
    );
    let response = change(&EdgeChange::PurgeAssets(rid(PIPE), &assets)).exchange(
        CreatePurgeRequest::request(PIPE)?.with(CreatePurgeRequest::ASSETS, &assets)?,
        Method::Post,
        &path,
        Some(&format!(r#"{{"pipeline_id":"{PIPE}","assets":{targets}}}"#)),
        &pending,
    );
    assert_eq!(
        response.data()?.edge_purge_state()?,
        EdgePurgeState::Pending
    );
    let _ = read().exchange(
        ListPurgeRequests::request()?
            .with(ListPurgeRequests::PROJECT_ID, PROJECT)?
            .with(ListPurgeRequests::PIPELINE_ID, PIPE)?,
        Method::Get,
        &format!("{path}?project_id={PROJECT}&pipeline_id={PIPE}"),
        None,
        &format!(r#"{{"purge_requests":[{pending}],"total_count":1}}"#),
    );
    for (state, expected) in [
        ("done", EdgePurgeState::Done),
        ("error", EdgePurgeState::Failed),
        ("later", EdgePurgeState::Unknown),
    ] {
        let get = read().exchange(
            GetPurgeRequest::request(OTHER)?,
            Method::Get,
            &format!("{path}/{OTHER}"),
            None,
            &pending.replace("pending", state),
        );
        assert_eq!(get.data()?.edge_purge_state()?, expected);
    }
    let _ = change(&EdgeChange::PurgeAll(rid(PIPE))).exchange(
        CreatePurgeRequest::request(PIPE)?.with(CreatePurgeRequest::ALL, true)?,
        Method::Post,
        &path,
        Some(&format!(r#"{{"pipeline_id":"{PIPE}","all":true}}"#)),
        &format!(r#"{{"id":"{OTHER}","pipeline_id":"{PIPE}","status":"pending","all":true}}"#),
    );
    Ok(())
}

#[test]
fn provider_validation_is_not_a_local_connection_or_assumption_of_validity() -> Result<()> {
    let response = change(&EdgeChange::CheckDomain(HOST, "cdn.example.com")).exchange(
        CheckDomain::request(PROJECT, HOST, "cdn.example.com")?,
        Method::Post,
        &format!("{BASE}/check-domain"),
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","fqdn":"{HOST}","cname":"cdn.example.com"}}"#
        )),
        r#"{"is_valid":false}"#,
    );
    assert!(
        !response
            .data()?
            .get(CheckDomainResponse::IS_VALID)?
            .required()?
    );
    let lb = InputScalewayLB::object(OTHER, "fr-par-1", FRONT, true, HOST, false, NETWORK)?;
    let reviewed = EdgeBalancer {
        id: rid(OTHER),
        zone: ok(Zone::parse("fr-par-1")),
        frontend: rid(FRONT),
        tls: true,
        domain: Some(HOST),
        websocket: false,
        network: Some(rid(NETWORK)),
    };
    let _=change(&EdgeChange::CheckBalancer(reviewed)).exchange(CheckLBOrigin::request(&lb)?,Method::Post,
        &format!("{BASE}/check-lb-origin"),
        Some(&format!(r#"{{"lb":{{"id":"{OTHER}","zone":"fr-par-1","frontend_id":"{FRONT}","is_ssl":true,"domain_name":"{HOST}","has_websocket":false,"private_network_id":"{NETWORK}"}}}}"#)),
        r#"{"is_valid":false,"error_type":"timeout"}"#);
    let reference = InputCheckPEMChainRequestSecretChain::object(OTHER, "fr-par")?;
    let _=change(&EdgeChange::CheckSecret(HOST,rid(OTHER),Region::FrPar)).exchange(
        CheckPEMChain::request(PROJECT,HOST)?.with(CheckPEMChain::SECRET,&reference)?,Method::Post,
        &format!("{BASE}/check-pem-chain"),
        Some(&format!(r#"{{"project_id":"{PROJECT}","fqdn":"{HOST}","secret":{{"secret_id":"{OTHER}","secret_region":"fr-par"}}}}"#)),
        r#"{"is_valid":true}"#);
    Ok(())
}
