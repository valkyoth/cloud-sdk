use super::*;
use crate::control::execute::Delivery;

// Only the reply varies here. Positive fixtures separately assert exact request bytes.
fn invalid<O: Operation>(
    cx: Case<'_>,
    request: &Record<'_, O>,
    reply: &str,
    reason: ContractError,
) {
    let planning = cx.client::<O>(&[]);
    let prepared = ok(planning.prepare(request, cx.intent));
    ok(prepared.inspect(|method, target, body| {
        let fields = &[
            RequestHeader::accept(MediaType::JSON),
            RequestHeader::content_type(ContentType::JSON),
        ];
        let headers: &[_] = if body.is_some() {
            fields
        } else {
            &[RequestHeader::accept(MediaType::JSON)]
        };
        let expected = ExpectedRequest::new(method, ok(RequestTarget::new(target)))
            .with_body(body.unwrap_or_default())
            .with_headers(ok(RequestHeaders::new(headers)));
        let fixture = ResponseFixture::success(ok(FixtureBody::new(reply.as_bytes())))
            .with_content_type("application/json");
        let cases = [MockExchange::new(expected, fixture)];
        for mode in 0..3 {
            let client = cx.client::<O>(&cases);
            let mut storage = PlanStorage::new();
            let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
            let mut run = ok(plan.authorize(CLOCK()));
            let mut bytes = [0; 4096];
            let mut headers = [0; 1024];
            let result = match mode {
                0 => run.execute_blocking(&client, &CLOCK, WALL, &mut bytes, &mut headers),
                1 => send(run.execute_async(&client, &CLOCK, WALL, &mut bytes, &mut headers)),
                _ => {
                    ready(run.execute_local_async(&client, &CLOCK, WALL, &mut bytes, &mut headers))
                }
            };
            let Err(CallError::Decode(actual)) = result else {
                unreachable!("{} mode {mode}: expected decode error", O::ID)
            };
            assert_eq!(actual, reason, "{} mode {mode}", O::ID);
            assert_eq!(run.delivery(), Delivery::Checked);
            assert!(
                run.execute_blocking(&client, &CLOCK, WALL, &mut bytes, &mut headers)
                    .is_err()
            );
            assert!(client.transport.is_complete());
        }
    }));
}

#[test]
fn malformed_inventory_and_mismatched_deployment_evidence() -> Result<()> {
    for bad in [
        r#"{"nodes":[{"ip":"not-an-ip"}],"total_count":1}"#,
        r#"{"nodes":[],"total_count":1}"#,
        r#"{"nodes":[],"total_count":"0"}"#,
        r#"{"nodes":[],"total_count":0,"other":true}"#,
    ] {
        invalid(public(), &ListNodes::request()?, bad, ContractError::Value);
    }
    let data = pipeline("ready", "[]");
    for key in [ORG, PROJECT, PIPE] {
        invalid(
            read(),
            &GetPipeline::request(PIPE)?,
            &data.replace(key, OTHER),
            ContractError::Scope,
        );
    }
    let pages = ListPipelines::request()?.with(ListPipelines::PROJECT_ID, PROJECT)?;
    invalid(
        read(),
        &pages,
        &format!(r#"{{"pipelines":[{data},{data}],"total_count":2}}"#),
        ContractError::Duplicate,
    );
    invalid(
        read(),
        &pages,
        &format!(r#"{{"pipelines":[{data}],"total_count":0}}"#),
        ContractError::Value,
    );
    let stage = format!(
        r#"{{"pipeline_id":"{OTHER}","id":"{BACK}","status":"active","scaleway_s3":{{"bucket_name":"site-assets","bucket_region":"fr-par"}}}}"#
    );
    let item = format!(r#"{{"pipeline":{data},"backend_stages":[{stage}]}}"#);
    invalid(
        read(),
        &ListPipelinesWithStages::request()?.with(ListPipelinesWithStages::PROJECT_ID, PROJECT)?,
        &format!(r#"{{"pipelines":[{item}],"total_count":1}}"#),
        ContractError::Scope,
    );
    let cache = format!(
        r#"{{"id":"{CACHE}","pipeline_id":"{PIPE}","status":"active","fallback_ttl":"60s","backend_stage_id":"{OTHER}"}}"#
    );
    let missing = format!(
        r#"{{"pipeline":{data},"backend_stages":[],"cache_stages":[{cache}],"dns_stages":[],"route_stages":[],"tls_stages":[],"waf_stages":[]}}"#
    );
    invalid(
        read(),
        &ListPipelinesWithStages::request()?.with(ListPipelinesWithStages::PROJECT_ID, PROJECT)?,
        &format!(r#"{{"pipelines":[{missing}],"total_count":1}}"#),
        ContractError::Scope,
    );
    invalid(
        read(),
        &GetBilling::request(PROJECT)?,
        r#"{"current_plan":{"plan_name":"starter"},"total_cost":{"currency_code":"EUR","units":"1","nanos":-2}}"#,
        ContractError::Value,
    );
    invalid(
        change(&EdgeChange::SelectPlan("advanced")),
        &SelectPlan::request(PROJECT, "advanced")?,
        r#"{"plan_name":"starter"}"#,
        ContractError::Scope,
    );
    Ok(())
}

#[test]
fn http_success_cannot_confirm_substituted_or_partially_applied_changes() -> Result<()> {
    let head = SetHeadStageRequestRemoveHeadStage::object()?
        .with(SetHeadStageRequestRemoveHeadStage::REMOVE_STAGE_ID, DNS)?;
    invalid(
        change(&EdgeChange::RemoveHead(rid(PIPE), rid(DNS))),
        &SetHeadStage::request(PIPE)?.with(SetHeadStage::REMOVE_HEAD_STAGE, &head)?,
        "{}",
        ContractError::Missing,
    );
    let cache = EdgeConfig::Cache {
        next: None,
        ttl: Some("60s"),
        cookies: Some(false),
    };
    let request = UpdateCacheStage::request(CACHE)?
        .with(UpdateCacheStage::FALLBACK_TTL, "60s")?
        .with(UpdateCacheStage::INCLUDE_COOKIES, false)?;
    let fields = format!(
        r#""id":"{CACHE}","pipeline_id":"{PIPE}","status":"active","backend_stage_id":"{BACK}""#
    );
    for changed in [
        r#""fallback_ttl":"1s","include_cookies":false"#,
        r#""fallback_ttl":"60s","include_cookies":true"#,
    ] {
        invalid(
            change(&EdgeChange::UpdateStage(rid(CACHE), cache)),
            &request,
            &format!("{{{fields},{changed}}}"),
            ContractError::Scope,
        );
    }
    let rule = UpdateWafStage::request(WAF)?.with(UpdateWafStage::MODE, "enable")?;
    let review = EdgeConfig::Waf {
        backend: None,
        mode: Some("enable"),
        level: None,
        exclusions: None,
    };
    invalid(
        change(&EdgeChange::UpdateStage(rid(WAF), review)),
        &rule,
        &format!(
            r#"{{"id":"{WAF}","pipeline_id":"{PIPE}","backend_stage_id":"{BACK}","mode":"disable","paranoia_level":2,"status":"active"}}"#
        ),
        ContractError::Scope,
    );
    invalid(
        change(&EdgeChange::SetEndpoints(rid(PIPE), &[rid(OTHER)])),
        &SetPipelineVPCEndpoints::request(PIPE, &[OTHER])?,
        &format!(r#"{{"pipeline_id":"{PIPE}","vpc_endpoints":[],"total_count":0}}"#),
        ContractError::Scope,
    );
    let response =
        format!(r#"{{"id":"{OTHER}","pipeline_id":"{PIPE}","status":"pending","all":true}}"#);
    invalid(
        change(&EdgeChange::PurgeAssets(rid(PIPE), &["/logo.png"])),
        &CreatePurgeRequest::request(PIPE)?.with(CreatePurgeRequest::ASSETS, &["/logo.png"])?,
        &response,
        ContractError::Scope,
    );
    let input = ScalewayServerlessContainerBackendConfigInput::object("fr-par", OTHER)?;
    let review = EdgeConfig::Backend(EdgeOrigin::Container(Region::FrPar, rid(OTHER)));
    let request = CreateBackendStage::request(PIPE)?
        .with(CreateBackendStage::SCALEWAY_SERVERLESS_CONTAINER, &input)?;
    invalid(
        change(&EdgeChange::CreateStage(rid(PIPE), review)),
        &request,
        &format!(
            r#"{{"id":"{BACK}","pipeline_id":"{PIPE}","status":"active","scaleway_s3":{{"bucket_name":"site-assets","bucket_region":"fr-par"}}}}"#
        ),
        ContractError::Scope,
    );
    let secret = TLSSecretInput::object(OTHER, "fr-par")?;
    let reviews = [(rid(OTHER), Region::FrPar)];
    let cert = EdgeConfig::Tls {
        next: Some(EdgeStage::Cache(rid(CACHE))),
        certificate: Some(EdgeCertificate::Secrets(&reviews)),
    };
    invalid(
        change(&EdgeChange::CreateStage(rid(PIPE), cert)),
        &CreateTLSStage::request(PIPE)?
            .with(CreateTLSStage::SECRETS, &[&secret])?
            .with(CreateTLSStage::CACHE_STAGE_ID, CACHE)?,
        &format!(
            r#"{{"id":"{TLS}","pipeline_id":"{PIPE}","status":"active","cache_stage_id":"{CACHE}","managed_certificate":false,"secrets":[{{"secret_id":"{OTHER}","region":"nl-ams"}}]}}"#
        ),
        ContractError::Scope,
    );
    Ok(())
}

#[test]
fn misplaced_duplicate_or_broader_rules_fail_after_dispatch() -> Result<()> {
    let condition =
        RuleHttpMatchInput::object()?.with(RuleHttpMatchInput::METHOD_FILTERS, &["get"])?;
    let item = SetRouteRulesRequestRouteRule::object()?
        .with(SetRouteRulesRequestRouteRule::RULE_HTTP_MATCH, &condition)?
        .with(SetRouteRulesRequestRouteRule::BACKEND_STAGE_ID, BACK)?;
    let rules = [&item];
    let review = [EdgeRule {
        methods: &["get"],
        path: None,
        host: None,
        next: EdgeStage::Backend(rid(BACK)),
    }];
    let decision = EdgeChange::AddRules(rid(ROUTE), EdgePosition::After(3), &review);
    let request = AddRouteRules::request(ROUTE, &rules)?.with(AddRouteRules::AFTER_POSITION, 3)?;
    let fields = format!(r#""backend_stage_id":"{BACK}","route_stage_id":"{ROUTE}""#);
    let moved =
        format!(r#"{{{fields},"position":1,"rule_http_match":{{"method_filters":["get"]}}}}"#);
    let broader = format!(r#"{{{fields},"position":4,"rule_http_match":{{}}}}"#);
    for row in [&moved, &broader] {
        invalid(
            change(&decision),
            &request,
            &format!(r#"{{"route_rules":[{row}]}}"#),
            ContractError::Scope,
        );
    }
    invalid(
        read(),
        &SearchRouteRules::request()?.with(SearchRouteRules::PROJECT_ID, PROJECT)?,
        &format!(r#"{{"route_rules":[{moved},{moved}],"total_count":2}}"#),
        ContractError::Combination,
    );
    Ok(())
}
