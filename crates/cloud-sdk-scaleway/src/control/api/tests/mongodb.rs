use super::*;
use crate::control::MongoDbChange as Change;
use crate::control::mongodb::{v1::api as v1, v1alpha1::api as alpha};
use crate::identity::{Region, ResourceId};
use crate::wire::scalar::Timestamp;
use alloc::{format, string::String};

const ID: &str = "33333333-3333-4333-8333-333333333333";
const SNAP: &str = "44444444-4444-4444-8444-444444444444";
const COPY: &str = "55555555-5555-4555-8555-555555555555";
const END: &str = "66666666-6666-4666-8666-666666666666";
const NETWORK: &str = "77777777-7777-4777-8777-777777777777";
const JOB: &str = "88888888-8888-4888-8888-888888888888";
const NODE: &str = "mgdb-pro2-l";
const V1: &str = "/mongodb/v1/regions/fr-par";
const ALPHA: &str = "/mongodb/v1alpha1/regions/fr-par";
const GB: u64 = 1_000_000_000;
const CERT: &str =
    r#"{"name":"ca.pem","content_type":"application/x-pem-file","content":"Y2VydA=="}"#;

fn now() -> Timestamp {
    ok(Timestamp::parse("2025-06-15T00:00:00Z"))
}

fn scope() -> Case<'static> {
    Case {
        account: project(),
        locality: Locality::Regional(Region::FrPar),
        intent: Intent::default(),
    }
}

fn review<'a, O: Operation>(record: &'a Record<'a, O>) -> MongoDbReview<'a> {
    MongoDbReview::for_request(project(), Region::FrPar, record)
}

fn approved<'a>(r: &'a MongoDbReview<'a>) -> Case<'a> {
    Case {
        intent: Intent::default().mongodb(r).sensitive(),
        ..scope()
    }
}

// Build separate approved and submitted records. The exact expected bytes
// and replies are authored independently of the schema projection.
macro_rules! exchange {
    ($record:expr, |$r:ident| $review:expr, $method:ident, $target:expr, $body:expr, $reply:expr $(,)?) => {{
        let input = $record;
        let $r = review(&input);
        let evidence = $review;
        approved(&evidence).exchange($record, Method::$method, $target, $body, $reply)
    }};
}

fn instance() -> String {
    format!(
        r#"{{
        "id":"{ID}","name":"orders","organization_id":"{ORG}","project_id":"{PROJECT}",
        "region":"fr-par","srn":"srn://mongodb.scw.eu/regions/fr-par/instances/{ID}",
        "status":"ready","version":"7.0","node_amount":3,"node_type":"{NODE}",
        "volume":{{"type":"sbs_5k","size_bytes":"10000000000"}},
        "tags":["prod","team=api"],"upgradable_versions":["8.0"],
        "endpoints":[{{"id":"{END}","dns_record":"{ID}.mgdb.fr-par.scw.cloud","port":27017,"public_network":{{}}}}]
    }}"#
    )
}

fn legacy() -> String {
    format!(
        r#"{{
        "id":"{ID}","name":"orders","project_id":"{PROJECT}","region":"fr-par",
        "status":"ready","version":"7.0.12","node_number":1,"node_type":"{NODE}",
        "volume":{{"type":"sbs_5k","size":10000000000}},"tags":["prod"],
        "endpoints":[{{"id":"{END}","ips":["192.0.2.1"],"dns_records":["{ID}.mgdb.fr-par.scw.cloud"],
            "port":27017,"private_network":{{"private_network_id":"{NETWORK}"}}}}]
    }}"#
    )
}

fn parent() -> Result<ControlResponse<v1::GetInstance>> {
    Ok(scope().exchange(
        v1::GetInstance::request(ID)?,
        Method::Get,
        &format!("{V1}/instances/{ID}"),
        None,
        &instance(),
    ))
}

fn alpha_parent() -> Result<ControlResponse<alpha::GetInstance>> {
    Ok(scope().exchange(
        alpha::GetInstance::request(ID)?,
        Method::Get,
        &format!("{ALPHA}/instances/{ID}"),
        None,
        &legacy(),
    ))
}

fn offers() -> String {
    format!(
        r#"{{"node_types":[{{
        "name":"{NODE}","stock_status":"available","disabled":false,"beta":false,
        "vcpus":4,"memory_bytes":"16000000000",
        "available_volume_types":[{{"type":"sbs_5k","min_size_bytes":10000000000,
            "max_size_bytes":80000000000,"chunk_size_bytes":1000000000}}]
    }}],"total_count":1}}"#
    )
}

fn nodes() -> Result<ControlResponse<v1::ListNodeTypes>> {
    use v1::ListNodeTypes as List;
    Ok(scope().exchange(
        List::request()?
            .with(List::INCLUDE_DISABLED, false)?
            .with(List::PAGE, 1)?
            .with(List::PAGE_SIZE, 5)?
            .with(List::PROJECT_ID, PROJECT)?,
        Method::Get,
        &format!("{V1}/node-types?include_disabled=false&page=1&page_size=5&project_id={PROJECT}"),
        None,
        &offers(),
    ))
}

fn alpha_nodes() -> Result<ControlResponse<alpha::ListNodeTypes>> {
    use alpha::ListNodeTypes as List;
    Ok(scope().exchange(
        List::request()?
            .with(List::INCLUDE_DISABLED_TYPES, true)?
            .with(List::PAGE, 1)?
            .with(List::PAGE_SIZE, 5)?,
        Method::Get,
        &format!("{ALPHA}/node-types?include_disabled_types=true&page=1&page_size=5"),
        None,
        &offers().replace("_bytes", ""),
    ))
}

#[test]
fn discovery_checks_both_engine_tracks_and_offer_units() -> Result<()> {
    use alpha::ListVersions as A;
    use v1::ListVersions as V;
    assert_eq!(nodes()?.page().map(Page::count), Some(1));
    assert_eq!(alpha_nodes()?.page().and_then(Page::total), Some(1));
    let versions = scope().exchange(V::request()?.with(V::VERSION,"7.0")?
        .with(V::PAGE,1)?.with(V::PAGE_SIZE,2)?,Method::Get,
        &format!("{V1}/versions?version=7.0&page=1&page_size=2"),None,
        r#"{"versions":[{"version":"7.0","released_at":"2024-01-01T00:00:00Z","end_of_life_at":null}],"total_count":1}"#);
    assert_eq!(versions.page().map(Page::count), Some(1));
    let old = scope().exchange(A::request()?.with(A::VERSION,"7.0.12")?.with(A::PAGE,1)?.with(A::PAGE_SIZE,2)?,
        Method::Get,&format!("{ALPHA}/versions?version=7.0.12&page=1&page_size=2"),None,
        r#"{"versions":[{"version":"7.0.12","available_settings":[{"name":"limit","property_type":"INT","int_min":1,"int_max":10}]}],"total_count":"1"}"#);
    assert_eq!(old.page().and_then(Page::total), Some(1));
    Ok(())
}

#[test]
fn matching_instance_filters_and_page_evidence() -> Result<()> {
    use alpha::ListInstances as A;
    use v1::ListInstances as V;
    let stable =scope().exchange(V::request()?.with(V::TAGS,&["prod","team=api"])?
        .with(V::NAME,"ord")?.with(V::ORDER_BY,"name_asc")?.with(V::ORGANIZATION_ID,ORG)?
        .with(V::PROJECT_ID,PROJECT)?.with(V::HAS_MAINTENANCE,false)?.with(V::PAGE,1)?.with(V::PAGE_SIZE,3)?,
        Method::Get,&format!("{V1}/instances?tags=prod&tags=team%3Dapi&name=ord&order_by=name_asc&organization_id={ORG}&project_id={PROJECT}&has_maintenance=false&page=1&page_size=3"),
        None,&format!(r#"{{"instances":[{}],"total_count":"1"}}"#,instance()));
    assert_eq!(stable.page().map(Page::count), Some(1));
    let old =scope().exchange(A::request()?.with(A::TAGS,&["prod"])?.with(A::NAME,"orders")?
        .with(A::ORDER_BY,"name_desc")?.with(A::ORGANIZATION_ID,ORG)?.with(A::PROJECT_ID,PROJECT)?
        .with(A::PAGE,1)?.with(A::PAGE_SIZE,1)?,Method::Get,
        &format!("{ALPHA}/instances?tags=prod&name=orders&order_by=name_desc&organization_id={ORG}&project_id={PROJECT}&page=1&page_size=1"),
        None,&format!(r#"{{"instances":[{}],"total_count":7}}"#,legacy()));
    assert_eq!(old.page().and_then(Page::total), Some(7));
    Ok(())
}

mod lifecycle;

mod access;

mod backups;

mod delivery;

mod permissions;

mod recovery;

mod invalid;
