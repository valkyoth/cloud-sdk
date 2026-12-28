use super::*;
use crate::control::dedicated_ai::{
    Acceptance, Capacity, Exposure, InferenceReview as Review, SourceReview,
};
use crate::control::inference::v1::api as inf;
use crate::identity::{Region, ResourceId};
use alloc::{format, string::String};
use cloud_sdk::transport::{DeliveryClassified, DeliveryPhase};
use inf::{
    CreateDeployment, CreateEndpoint, CreateModel, DeleteDeployment, DeleteEndpoint, DeleteModel,
    Deployment, DeploymentQuantizationInput, EndpointPrivateNetworkDetailsInput as Private,
    EndpointPublicNetworkDetailsInput as Public, EndpointSpec, GetDeployment,
    GetDeploymentCertificate, GetModel, GetModelEula, ListDeployments, ListModels, ListNodeTypes,
    ModelSource, UpdateDeployment, UpdateEndpoint, VerifyModel,
};

mod deployments;
mod endpoints;
mod limits;
mod models;

const BASE: &str = "/inference/v1/regions/fr-par";
const MODEL: &str = "33333333-3333-4333-8333-333333333333";
const POOL: &str = "44444444-4444-4444-8444-444444444444";
const NETWORK: &str = "55555555-5555-4555-8555-555555555555";
const PUBLIC: &str = "66666666-6666-4666-8666-666666666666";
const PRIVATE: &str = "77777777-7777-4777-8777-777777777777";
const OTHER: &str = "88888888-8888-4888-8888-888888888888";
const SUPPORT: &str = r#"[{"node_type_name":"L4","quantizations":[{"quantization_bits":8,"allowed":true,"max_context_size":8192},{"quantization_bits":16,"allowed":true,"max_context_size":4096},{"quantization_bits":4,"allowed":false,"max_context_size":0}]}]"#;

fn rid(s: &str) -> ResourceId<'_> {
    ok(ResourceId::new(s))
}

fn read() -> Case<'static> {
    Case {
        account: project(),
        locality: Locality::Regional(Region::FrPar),
        intent: Intent::default().sensitive(),
    }
}

fn approved<'a>(choice: &'a Review<'a>) -> Case<'a> {
    Case {
        intent: read().intent.inference(choice),
        ..read()
    }
}

fn page(name: &str, item: &str) -> String {
    format!(r#"{{"{name}":[{item}],"total_count":1}}"#)
}

fn model() -> String {
    format!(
        r#"{{"id":"{MODEL}","project_id":"{PROJECT}","name":"lab/test-1","region":"fr-par","status":"ready","has_eula":true,"tags":["demo","tier 2"],"size_bytes":"1099511627776","parameter_size_bits":16,"nodes_support":[{{"nodes":{SUPPORT}}}],"srn":"srn://inference.scw.eu/regions/fr-par/models/{MODEL}"}}"#
    )
}

fn get_model(reply: &str) -> Result<ControlResponse<GetModel>> {
    Ok(read().exchange(
        GetModel::request(MODEL)?,
        Method::Get,
        &format!("{BASE}/models/{MODEL}"),
        None,
        reply,
    ))
}

fn terms(model: &ControlResponse<GetModel>) -> Result<ControlResponse<GetModelEula>> {
    Ok(approved(&Review::ReadTerms(model)).exchange(
        GetModelEula::request(MODEL)?,
        Method::Get,
        &format!("{BASE}/models/{MODEL}/eula"),
        None,
        r#"{"content":"Example terms\nRevision 1"}"#,
    ))
}

fn offer() -> &'static str {
    r#"{"name":"L4","region":"fr-par","stock_status":"available","disabled":false,"beta":false,"vcpus":8,"gpus":1,"memory":"34359738368","vram":25769803776}"#
}

fn offers(reply: &str) -> Result<ControlResponse<ListNodeTypes>> {
    Ok(Case {
        account: AccountScope::Unscoped,
        intent: Intent::default(),
        ..read()
    }
    .exchange(
        ListNodeTypes::request(false)?
            .with(ListNodeTypes::PAGE_SIZE, 25)?
            .with(ListNodeTypes::PAGE, 1)?,
        Method::Get,
        &format!("{BASE}/node-types?page=1&page_size=25&include_disabled_types=false"),
        None,
        &page("node_types", reply),
    ))
}

fn capacity<'a>(
    model: &'a ControlResponse<GetModel>,
    offers: &'a ControlResponse<ListNodeTypes>,
    terms: &'a ControlResponse<GetModelEula>,
) -> Capacity<'a> {
    Capacity {
        model,
        offers,
        node_type: "L4",
        replicas: 2,
        quantization_bits: Some(8),
        allow_beta: false,
        allow_low_stock: false,
        accepted: Some(Acceptance {
            model: rid(MODEL),
            terms,
        }),
    }
}

fn public() -> String {
    format!(
        r#"{{"id":"{PUBLIC}","url":"https://public.example.invalid/v1","public_network":{{}},"private_network":null,"disable_auth":false}}"#
    )
}

fn private() -> String {
    format!(
        r#"{{"id":"{PRIVATE}","url":"https://private.example.invalid","private_network":{{"private_network_id":"{NETWORK}"}},"disable_auth":true}}"#
    )
}

fn exposures() -> [Exposure<'static>; 2] {
    [
        Exposure {
            private_network: None,
            disable_auth: false,
        },
        Exposure {
            private_network: Some(rid(NETWORK)),
            disable_auth: true,
        },
    ]
}

fn deployment() -> String {
    let endpoints = format!("{},{}", private(), public());
    format!(
        r#"{{"id":"{POOL}","name":"demo-1","project_id":"{PROJECT}","status":"ready","tags":["demo","tier 2"],"node_type_name":"L4","endpoints":[{endpoints}],"size":2,"min_size":2,"max_size":2,"model_id":"{MODEL}","model_name":"lab/test-1","quantization":{{"bits":8}},"region":"fr-par","srn":"srn://inference.scw.eu/regions/fr-par/deployments/{POOL}"}}"#
    )
}

fn get_deployment(reply: &str) -> Result<ControlResponse<GetDeployment>> {
    Ok(read().exchange(
        GetDeployment::request(POOL)?,
        Method::Get,
        &format!("{BASE}/deployments/{POOL}"),
        None,
        reply,
    ))
}

fn one_endpoint() -> String {
    deployment().replace(&format!("{},", private()), "")
}

// Success fixtures assert exact bytes independently through Case::exchange.
// Here vary only the response and verify the dispatch is consumed even on error.
#[track_caller]
fn malformed<O: Operation>(cx: Case<'_>, request: &Record<'_, O>, reply: &str) {
    let planning = cx.client::<O>(&[]);
    let prepared = ok(planning.prepare(request, cx.intent));
    ok(prepared.inspect(|method, target, body| {
        let json = [
            RequestHeader::accept(MediaType::JSON),
            RequestHeader::content_type(ContentType::JSON),
        ];
        let headers: &[_] = if body.is_some() {
            &json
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
            let mut bytes = alloc::vec![1; reply.len().max(4096)];
            let mut headers = [1; 1024];
            let result = match mode {
                0 => run.execute_blocking(&client, &CLOCK, WALL, &mut bytes, &mut headers),
                1 => send(run.execute_async(&client, &CLOCK, WALL, &mut bytes, &mut headers)),
                _ => {
                    ready(run.execute_local_async(&client, &CLOCK, WALL, &mut bytes, &mut headers))
                }
            };
            let Err(error @ CallError::Decode(_)) = result else {
                unreachable!("{} mode {mode}: expected decode error: {result:?}", O::ID);
            };
            assert_eq!(error.delivery_phase(), DeliveryPhase::ResponseStarted);
            assert!(bytes.iter().chain(&headers).all(|n| *n == 0));
            assert!(client.transport.is_complete());
            assert!(
                run.execute_blocking(&client, &CLOCK, WALL, &mut bytes, &mut headers)
                    .is_err()
            );
        }
    }));
}

#[test]
fn routes_scope_and_page_counts_are_not_interchangeable() -> Result<()> {
    use crate::control::generative_apis::v1::api::ListConsumptionLimits;
    assert!(GetModel::route(Locality::Global).is_err());
    assert!(GetDeployment::route(Locality::Regional(Region::NlAms)).is_err());
    assert!(ListConsumptionLimits::route(read().locality).is_err());
    assert!(ListConsumptionLimits::route(Locality::Global).is_ok());
    let cx = read();
    let scope = ListModels::request()?.with(ListModels::PROJECT_ID, PROJECT)?;
    let org_list = ListModels::request()?.with(ListModels::ORGANIZATION_ID, ORG)?;
    cx.rejects(&org_list, ContractError::Scope);
    cx.rejects(&ListModels::request()?, ContractError::Scope);
    Case {
        intent: Intent::default(),
        ..cx
    }
    .rejects(&scope, ContractError::Intent);
    let organization = Case {
        account: org(),
        ..read()
    };
    organization.rejects(&GetModel::request(MODEL)?, ContractError::Scope);
    let reply = organization.exchange(
        org_list,
        Method::Get,
        &format!("{BASE}/models?organization_id={ORG}"),
        None,
        &page("models", &model()),
    );
    assert_eq!(reply.page().map(Page::count), Some(1));
    let wrong = ListDeployments::request()?.with(ListDeployments::PROJECT_ID, OTHER)?;
    cx.rejects(&wrong, ContractError::Scope);
    cx.rejects(
        &ListNodeTypes::request(true)?.with(ListNodeTypes::PAGE, 0)?,
        ContractError::Value,
    );
    cx.rejects(
        &ListNodeTypes::request(true)?.with(ListNodeTypes::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    let nodes = ListNodeTypes::request(false)?;
    for item in [
        offer().replace("available", "unknown"),
        offer().replace("fr-par", "nl-ams"),
        offer().replace(r#""disabled":false"#, r#""disabled":true"#),
        offer().replace(r#""gpus":1"#, r#""gpus":0"#),
        offer().replace("34359738368", "18446744073709551616"),
    ] {
        malformed(cx, &nodes, &page("node_types", &item));
    }
    malformed(cx, &nodes, r#"{"node_types":[]}"#);
    malformed(
        cx,
        &scope,
        &format!(r#"{{"models":[{},{}],"total_count":2}}"#, model(), model()),
    );
    malformed(
        cx,
        &scope,
        &page("models", &model().replace(PROJECT, OTHER)),
    );
    let tagged = ListModels::request()?
        .with(ListModels::PROJECT_ID, PROJECT)?
        .with(ListModels::TAGS, &["demo", "missing"])?;
    malformed(cx, &tagged, &page("models", &model()));
    let late = scope
        .with(ListModels::PAGE, 2)?
        .with(ListModels::PAGE_SIZE, 25)?;
    malformed(cx, &late, &page("models", &model()));
    Ok(())
}

#[test]
fn private_native_precision_without_license_or_implicit_auth_change() -> Result<()> {
    let source = model().replace(r#""has_eula":true"#, r#""has_eula":false"#);
    let checked = get_model(&source)?;
    let catalog = offers(&offer().replace("available", "low_stock"))?;
    let plan = Capacity {
        model: &checked,
        offers: &catalog,
        node_type: "L4",
        replicas: 2,
        quantization_bits: None,
        allow_beta: false,
        allow_low_stock: true,
        accepted: None,
    };
    let networks = [Exposure {
        private_network: Some(rid(NETWORK)),
        disable_auth: false,
    }];
    let choice = Review::Create {
        name: "demo-1",
        capacity: plan,
        endpoints: &networks,
    };
    let details = Private::object()?.with(Private::PRIVATE_NETWORK_ID, NETWORK)?;
    let endpoint = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &details)?;
    let specs = [&endpoint];
    let request = CreateDeployment::request("demo-1", PROJECT, MODEL, "L4", 2, 2, &specs)?;
    let body = format!(
        r#"{{"name":"demo-1","project_id":"{PROJECT}","model_id":"{MODEL}","node_type_name":"L4","min_size":2,"max_size":2,"endpoints":[{{"private_network":{{"private_network_id":"{NETWORK}"}}}}]}}"#
    );
    let response = deployment()
        .replace(&format!(",{}", public()), "")
        .replace("true", "false")
        .replace(r#""demo","tier 2""#, "")
        .replace(r#""quantization":{"bits":8},"#, "");
    let cx = approved(&choice);
    malformed(cx, &request, &response.replace("false", "true"));
    let result = cx.exchange(
        request,
        Method::Post,
        &format!("{BASE}/deployments"),
        Some(&body),
        &response,
    );
    assert!(matches!(
        result.data()?.get(Deployment::QUANTIZATION)?,
        Presence::Absent
    ));
    Ok(())
}
