use super::*;
use crate::control::redis::v1::api::*;
use crate::identity::Zone;
use RedisEffect::*;
use alloc::{format, string::String};

mod access;
mod endpoints;
mod failures;
mod guards;
mod lifecycle;
mod observe;
mod settings;

const BASE: &str = "/redis/v1/zones/fr-par-1";
const ID: &str = "33333333-3333-4333-8333-333333333333";
const ACL: &str = "44444444-4444-4444-8444-444444444444";
const ENDPOINT: &str = "55555555-5555-4555-8555-555555555555";
const NETWORK: &str = "66666666-6666-4666-8666-666666666666";
const OTHER: &str = "77777777-7777-4777-8777-777777777777";
const VERSION: &str = "7.0.5";
const SKU: &str = "RED1-micro";
const CURRENT: &str = r#"{"value":"60","name":"timeout"}"#;

fn case() -> Case<'static> {
    Case {
        locality: Locality::Zonal(Zone::FrPar1),
        account: project(),
        intent: Intent::default().sensitive(),
    }
}

fn approved<'a>(e: &'a RedisReview<'a>) -> Case<'a> {
    Case {
        intent: Intent::default().sensitive().redis(e),
        ..case()
    }
}

fn inventory() -> Case<'static> {
    Case {
        account: AccountScope::Unscoped,
        intent: Intent::default(),
        ..case()
    }
}

fn acl() -> String {
    format!(r#"{{"id":"{ACL}","ip_cidr":"192.0.2.0/24","description":"office"}}"#)
}

fn public() -> String {
    format!(r#"{{"id":"{ENDPOINT}","public_network":{{}},"port":6379,"ips":["192.0.2.10"]}}"#)
}

fn cluster() -> String {
    format!(
        concat!(
            r#"{{"id":"{}","name":"cache","project_id":"{}","status":"ready","version":"7.0.5","#,
            r#""endpoints":[{}],"tags":["cache","tier 2"],"node_type":"RED1-micro","#,
            r#""created_at":"2026-03-05T00:00:00Z","updated_at":"2026-04-04T12:00:00Z","#,
            r#""tls_enabled":true,"cluster_settings":[{}],"acl_rules":[{}],"cluster_size":3,"#,
            r#""zone":"fr-par-1","user_name":"cache-user","upgradable_versions":["7.2.0"],"#,
            r#""srn":"srn://redis.scw.eu/zones/fr-par-1/clusters/{}"}}"#
        ),
        ID,
        PROJECT,
        public(),
        CURRENT,
        acl(),
        ID
    )
}

fn read(reply: &str) -> Result<ControlResponse<GetCluster>> {
    Ok(case().exchange(
        GetCluster::request(ID)?,
        Method::Get,
        &format!("{BASE}/clusters/{ID}"),
        None,
        reply,
    ))
}

fn version_list() -> &'static str {
    concat!(
        r#"{"versions":[{"version":"7.0.5","zone":"fr-par-1","available_settings":["#,
        r#"{"name":"timeout","type":"INT","min_value":"0","max_value":"86400","deprecated":false},"#,
        r#"{"name":"appendonly","type":"BOOLEAN","deprecated":false},"#,
        r#"{"name":"maxmemory-policy","type":"STRING","regex":"^(noeviction|allkeys-lru)$"}]},"#,
        r#"{"version":"7.2.0","zone":"fr-par-1","released_at":"2023-08-15T00:00:00Z","end_of_life_at":null}],"total_count":2}"#
    )
}

fn versions() -> Result<ControlResponse<ListClusterVersions>> {
    let request = ListClusterVersions::request(false, false, false)?
        .with(ListClusterVersions::PAGE, 1)?
        .with(ListClusterVersions::PAGE_SIZE, 10)?;
    Ok(inventory().exchange(request,Method::Get,
        &format!("{BASE}/cluster-versions?include_disabled=false&include_beta=false&include_deprecated=false&page=1&page_size=10"),
        None,version_list()))
}

fn stock() -> &'static str {
    concat!(
        r#"{"node_types":[{"name":"RED1-micro","zone":"fr-par-1","stock_status":"available","#,
        r#""vcpus":2,"memory":"1073741824","disabled":false,"beta":false},"#,
        r#"{"name":"RED1-small","zone":"fr-par-1","stock_status":"low_stock","#,
        r#""vcpus":4,"memory":"2147483648","disabled":false,"beta":false}],"total_count":2}"#
    )
}

fn catalog(reply: &str) -> Result<ControlResponse<ListNodeTypes>> {
    let request = ListNodeTypes::request(false)?
        .with(ListNodeTypes::PAGE, 1)?
        .with(ListNodeTypes::PAGE_SIZE, 20)?;
    Ok(inventory().exchange(
        request,
        Method::Get,
        &format!("{BASE}/node-types?include_disabled_types=false&page=1&page_size=20"),
        None,
        reply,
    ))
}

fn create<'a>(
    versions: &'a ControlResponse<ListClusterVersions>,
    nodes: &'a ControlResponse<ListNodeTypes>,
) -> RedisReview<'a> {
    RedisReview::create(ok(ProjectId::new(PROJECT)), Zone::FrPar1)
        .versions(versions)
        .nodes(nodes)
}

#[test]
fn discovery_is_zonal_and_includes_required_false_filters() -> Result<()> {
    let engines = versions()?;
    assert_eq!(engines.page().map(Page::count), Some(2));
    let nodes = catalog(stock())?;
    assert_eq!(nodes.page().and_then(Page::total), Some(2));
    let list = nodes
        .data()?
        .get(ListNodeTypesResponse::NODE_TYPES)?
        .required()?;
    let first = list.iter().next().ok_or(ContractError::Missing)??;
    assert_eq!(first.get(NodeType::MEMORY)?.required()?, 1_073_741_824);
    Ok(())
}

#[test]
fn scoped_inventory_repeats_tags_and_checks_project_and_cluster() -> Result<()> {
    let list = ListClusters::request()?
        .with(ListClusters::PROJECT_ID, PROJECT)?
        .with(ListClusters::TAGS, &["cache", "tier 2"])?
        .with(ListClusters::NAME, "cache")?
        .with(ListClusters::ORDER_BY, "name_asc")?
        .with(ListClusters::VERSION, VERSION)?
        .with(ListClusters::PAGE, 1)?
        .with(ListClusters::PAGE_SIZE, 10)?;
    let path = format!(
        "{BASE}/clusters?tags=cache&tags=tier%202&name=cache&order_by=name_asc&project_id={PROJECT}&version=7.0.5&page=1&page_size=10"
    );
    let reply = case().exchange(
        list,
        Method::Get,
        &path,
        None,
        &format!(r#"{{"clusters":[{}],"total_count":1}}"#, cluster()),
    );
    assert_eq!(reply.page().map(Page::count), Some(1));
    let _ = Case {
        account: org(),
        ..case()
    }
    .exchange(
        ListClusters::request()?.with(ListClusters::ORGANIZATION_ID, ORG)?,
        Method::Get,
        &format!("{BASE}/clusters?organization_id={ORG}"),
        None,
        r#"{"clusters":[],"total_count":0}"#,
    );
    let observed = read(&cluster())?;
    assert!(
        observed
            .data()?
            .get(Cluster::ID)?
            .required()?
            .inspect(|s| s == ID)?
    );
    Ok(())
}
