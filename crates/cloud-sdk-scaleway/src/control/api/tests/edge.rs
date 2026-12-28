use super::super::edge_services::v1beta1::api::*;
use super::*;
use crate::identity::{BucketName, Region, ResourceId, Zone};
use alloc::{format, string::String};

mod failures;
mod guards;
mod policy;
mod stages;

const BASE: &str = "/edge-services/v1beta1";
const PIPE: &str = "33333333-3333-4333-8333-333333333333";
const BACK: &str = "44444444-4444-4444-8444-444444444444";
const CACHE: &str = "55555555-5555-4555-8555-555555555555";
const DNS: &str = "66666666-6666-4666-8666-666666666666";
const TLS: &str = "77777777-7777-4777-8777-777777777777";
const ROUTE: &str = "88888888-8888-4888-8888-888888888888";
const WAF: &str = "99999999-9999-4999-8999-999999999999";
const OTHER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const FRONT: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const NETWORK: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const HOST: &str = "static.example.com";

fn rid(id: &str) -> ResourceId<'_> {
    ok(ResourceId::new(id))
}

fn public() -> Case<'static> {
    Case {
        account: AccountScope::Unscoped,
        ..Case::default()
    }
}

fn read() -> Case<'static> {
    Case {
        account: project(),
        intent: Intent::default().sensitive().experimental(),
        ..Case::default()
    }
}

fn change<'a>(evidence: &'a EdgeChange<'a>) -> Case<'a> {
    Case {
        intent: read().intent.edge(ok(ProjectId::new(PROJECT)), evidence),
        ..read()
    }
}

fn pipeline(state: &str, issues: &str) -> String {
    format!(
        r#"{{"id":"{PIPE}","name":"content","description":"cdn","status":"{state}","errors":{issues},"project_id":"{PROJECT}","organization_id":"{ORG}"}}"#
    )
}

#[test]
fn global_nodes_and_plan_catalog_use_unscoped_authority() -> Result<()> {
    let cx = public();
    assert_eq!(
        ListNodes::route(Locality::Global)?,
        ok(crate::control::edge_route())
    );
    let response = cx.exchange(
        ListNodes::request()?,
        Method::Get,
        "/edge-services/v1beta1/nodes",
        None,
        r#"{"nodes":[{"ip":"192.0.2.18"},{"ip":"2001:db8::8"}],"total_count":2}"#,
    );
    assert!(response.page().is_none());
    let nodes = response.data()?.get(ListNodesResponse::NODES)?.required()?;
    assert_eq!(nodes.len(), 2);
    for node in nodes.iter() {
        assert!(
            node?
                .get(Node::IP)?
                .required()?
                .inspect(|ip| ip.parse::<core::net::IpAddr>().is_ok())?
        );
    }
    let _ = cx.exchange(
        ListPlans::request()?,
        Method::Get,
        "/edge-services/v1beta1/plans",
        None,
        r#"{"plans":[{"plan_name":"professional","wildcard_domain":true}],"total_count":1}"#,
    );
    read().rejects(&ListNodes::request()?, ContractError::Scope);
    read().rejects(&ListPlans::request()?, ContractError::Scope);
    Ok(())
}

#[test]
fn subscription_cost_and_termination_are_different_decisions() -> Result<()> {
    let plan = r#"{"plan_name":"professional"}"#;
    let path = format!("{BASE}/current-plan/{PROJECT}");
    let _ = read().exchange(
        GetCurrentPlan::request(PROJECT)?,
        Method::Get,
        &path,
        None,
        plan,
    );
    let _=read().exchange(GetBilling::request(PROJECT)?,Method::Get,&format!("{BASE}/billing/{PROJECT}"),None,
        r#"{"current_plan":{"plan_name":"professional"},"total_cost":{"currency_code":"EUR","units":"1","nanos":500000000}}"#);
    let select = SelectPlan::request(PROJECT, "professional")?;
    change(&EdgeChange::SelectPlan("starter")).rejects(&select, ContractError::Intent);
    let _ = change(&EdgeChange::SelectPlan("professional")).exchange(
        select,
        Method::Patch,
        &format!("{BASE}/current-plan"),
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","plan_name":"professional"}}"#
        )),
        plan,
    );
    let _ = change(&EdgeChange::DeleteCurrentPlan).exchange(
        DeleteCurrentPlan::request(PROJECT)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn pipeline_lifecycle_and_partial_deployment_observations() -> Result<()> {
    let path = format!("{BASE}/pipelines/{PIPE}");
    let pending = pipeline("pending", "[]");
    let active = pipeline("ready", "[]");
    let created = change(&EdgeChange::CreatePipeline("content")).exchange(
        CreatePipeline::request(PROJECT, "content", "cdn")?,
        Method::Post,
        &format!("{BASE}/pipelines"),
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","name":"content","description":"cdn"}}"#
        )),
        &pending,
    );
    assert_eq!(created.data()?.edge_deployment()?, EdgeDeployment::Pending);
    let updated = change(&EdgeChange::UpdatePipeline(rid(PIPE))).exchange(
        UpdatePipeline::request(PIPE)?.with(UpdatePipeline::DESCRIPTION, "cdn")?,
        Method::Patch,
        &path,
        Some(r#"{"description":"cdn"}"#),
        &active,
    );
    assert_eq!(updated.data()?.edge_deployment()?, EdgeDeployment::Ready);
    let errors = r#"[{"code":"tls_cert_expired","severity":"critical"}]"#;
    for (state, expected) in [
        ("ready", EdgeDeployment::Review),
        ("error", EdgeDeployment::Failed),
        ("warning", EdgeDeployment::Review),
        ("locked", EdgeDeployment::Locked),
        ("new_state", EdgeDeployment::Unknown),
    ] {
        let response = read().exchange(
            GetPipeline::request(PIPE)?,
            Method::Get,
            &path,
            None,
            &pipeline(state, errors),
        );
        assert_eq!(response.data()?.edge_deployment()?, expected);
    }
    let list = read().exchange(
        ListPipelines::request()?
            .with(ListPipelines::PROJECT_ID, PROJECT)?
            .with(ListPipelines::PAGE_SIZE, 2)?
            .with(ListPipelines::PAGE, 1)?,
        Method::Get,
        &format!("{BASE}/pipelines?page=1&page_size=2&project_id={PROJECT}"),
        None,
        &format!(r#"{{"pipelines":[{active}],"total_count":1}}"#),
    );
    assert_eq!(list.page().and_then(Page::total), Some(1));
    let backend = format!(
        r#"{{"id":"{BACK}","pipeline_id":"{PIPE}","status":"active","scaleway_s3":{{"bucket_name":"site-assets","bucket_region":"fr-par"}}}}"#
    );
    let cache = format!(
        r#"{{"id":"{CACHE}","pipeline_id":"{PIPE}","status":"active","fallback_ttl":"60s","backend_stage_id":"{BACK}"}}"#
    );
    let item = format!(
        r#"{{"pipeline":{active},"backend_stages":[{backend}],"cache_stages":[{cache}],"dns_stages":[],"route_stages":[],"tls_stages":[],"waf_stages":[]}}"#
    );
    let all = read().exchange(
        ListPipelinesWithStages::request()?.with(ListPipelinesWithStages::PROJECT_ID, PROJECT)?,
        Method::Get,
        &format!("{BASE}/pipelines-stages?project_id={PROJECT}"),
        None,
        &format!(r#"{{"pipelines":[{item}],"total_count":1}}"#),
    );
    let view = all
        .data()?
        .get(ListPipelinesWithStagesResponse::PIPELINES)?
        .required()?
        .iter()
        .next()
        .ok_or(ContractError::Missing)??
        .get(PipelineStages::PIPELINE)?
        .required()?;
    assert_eq!(view.edge_deployment()?, EdgeDeployment::Ready);
    let _ = change(&EdgeChange::DeletePipeline(rid(PIPE))).exchange(
        DeletePipeline::request(PIPE)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn private_endpoint_creation_membership_and_disconnection() -> Result<()> {
    let endpoint = format!(
        r#"{{"id":"{OTHER}","project_id":"{PROJECT}","region":"fr-par","private_network_id":"{NETWORK}"}}"#
    );
    let path = format!("{BASE}/vpc-endpoints/{OTHER}");
    let _ = change(&EdgeChange::CreateEndpoint(rid(NETWORK), Region::FrPar)).exchange(
        CreateVPCEndpoint::request(PROJECT, "fr-par", NETWORK)?,
        Method::Post,
        &format!("{BASE}/vpc-endpoints"),
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","region":"fr-par","private_network_id":"{NETWORK}"}}"#
        )),
        &endpoint,
    );
    let _ = read().exchange(
        GetVPCEndpoint::request(OTHER)?,
        Method::Get,
        &path,
        None,
        &endpoint,
    );
    let _ = read().exchange(
        ListVPCEndpoints::request()?.with(ListVPCEndpoints::PROJECT_ID, PROJECT)?,
        Method::Get,
        &format!("{BASE}/vpc-endpoints?project_id={PROJECT}"),
        None,
        &format!(r#"{{"vpc_endpoints":[{endpoint}],"total_count":1}}"#),
    );
    let set = format!("{BASE}/pipelines/{PIPE}/vpc-endpoints");
    let _ = change(&EdgeChange::SetEndpoints(rid(PIPE), &[rid(OTHER)])).exchange(
        SetPipelineVPCEndpoints::request(PIPE, &[OTHER])?,
        Method::Put,
        &set,
        Some(&format!(r#"{{"vpc_endpoint_ids":["{OTHER}"]}}"#)),
        &format!(r#"{{"pipeline_id":"{PIPE}","vpc_endpoints":[{endpoint}],"total_count":1}}"#),
    );
    let _ = change(&EdgeChange::ClearEndpoints(rid(PIPE))).exchange(
        SetPipelineVPCEndpoints::request(PIPE, &[])?,
        Method::Put,
        &set,
        Some(r#"{"vpc_endpoint_ids":[]}"#),
        &format!(r#"{{"pipeline_id":"{PIPE}","vpc_endpoints":[],"total_count":0}}"#),
    );
    let _ = change(&EdgeChange::DeleteEndpoint(rid(OTHER))).exchange(
        DeleteVPCEndpoint::request(OTHER)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}
