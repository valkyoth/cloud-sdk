use super::*;
use crate::control::kafka::v1alpha1::api::*;
use crate::wire::scalar::Timestamp;

const NODE_TYPE: &str = concat!(
    r#"{"name":"KAFKA-DEV-S","stock_status":"available","vcpus":2,"memory_bytes":"4000000000","disabled":false,"beta":true,"#,
    r#""srn":"srn://kafka.scw.eu/regions/fr-par/node-types/KAFKA-DEV-S","region":"fr-par","available_volume_types":["#,
    r#"{"type":"sbs_5k","min_size_bytes":"10000000000","max_size_bytes":"100000000000","chunk_size_bytes":"1000000000"}]}"#
);
const RELEASE: &str = concat!(
    r#"{"version":"4.0.0","end_of_life_at":"2029-01-01T00:00:00Z","region":"fr-par","#,
    r#""srn":"srn://kafka.scw.eu/regions/fr-par/versions/4.0.0","available_settings":["#,
    r#"{"name":"retention.ms","hot_configurable":false,"int_property":{"min":0,"max":1000,"default_value":500}},"#,
    r#"{"name":"ratio","float_property":{"min":0.0,"max":1.0,"default_value":0.1}},"#,
    r#"{"name":"policy","string_property":{"default_value":"delete","string_constraint":"delete|compact"}},"#,
    r#"{"name":"allow","bool_property":{"default_value":false}}]}"#
);

#[test]
fn catalog_matches_price_review_and_end_of_life() -> Result<()> {
    let cx = Case {
        intent: Intent::default(),
        ..cx()
    };
    let types = cx.exchange(
        ListNodeTypes::request()?
            .with(ListNodeTypes::INCLUDE_DISABLED_TYPES, false)?
            .with(ListNodeTypes::PAGE, 1)?
            .with(ListNodeTypes::PAGE_SIZE, 2)?,
        Method::Get,
        &format!("{K}/node-types?include_disabled_types=false&page=1&page_size=2"),
        None,
        &page("node_types", NODE_TYPE),
    );
    let versions = cx.exchange(
        ListVersions::request()?
            .with(ListVersions::VERSION, VERSION)?
            .with(ListVersions::PAGE_SIZE, 10)?,
        Method::Get,
        &format!("{K}/versions?version=4.0.0&page_size=10"),
        None,
        &page("versions", RELEASE),
    );
    assert_eq!(types.page().and_then(Page::total), Some(1));
    assert_eq!(versions.page().map(Page::count), Some(1));
    let offer = types
        .data()?
        .get(ListNodeTypesResponse::NODE_TYPES)?
        .required()?
        .iter()
        .next()
        .ok_or(ContractError::Missing)??;
    let version = versions
        .data()?
        .get(ListVersionsResponse::VERSIONS)?
        .required()?
        .iter()
        .next()
        .ok_or(ContractError::Missing)??;
    let networks = [id(PN)];
    let plan = plan(&networks);
    let at = Timestamp::parse("2026-07-01T00:00:00Z")?;
    plan.check_catalog(&offer, &version, at)?;
    let bad = KafkaPlan {
        version: "4.0.1",
        ..plan
    };
    assert_eq!(
        bad.check_catalog(&offer, &version, at),
        Err(ContractError::Scope)
    );
    let end = Timestamp::parse("2029-01-01T00:00:00Z")?;
    assert_eq!(
        plan.check_catalog(&offer, &version, end),
        Err(ContractError::Intent)
    );
    Ok(())
}

#[test]
fn malformed_catalog_entries_cannot_approve_capacity() -> Result<()> {
    for bad in [
        NODE_TYPE.replace("fr-par", "nl-ams"),
        NODE_TYPE.replace("false", "true"),
        NODE_TYPE.replace("1000000000\"", "0\""),
        NODE_TYPE.replace("100000000000", "1000"),
        NODE_TYPE.replace("/node-types/", "/versions/"),
    ] {
        cx().rejects_body(
            &ListNodeTypes::request()?,
            &format!("{K}/node-types"),
            &page("node_types", &bad),
        );
    }
    for bad in [
        RELEASE.replace("500", "1001"),
        RELEASE.replace("0.1", "1.1"),
        RELEASE.replace("retention.ms", "policy"),
        RELEASE.replace("4.0.0", "4.00.0"),
        RELEASE.replace(
            "false,\"int_property\"",
            r#"false,"bool_property":{"default_value":false},"int_property""#,
        ),
    ] {
        cx().rejects_body(
            &ListVersions::request()?,
            &format!("{K}/versions"),
            &page("versions", &bad),
        );
    }
    Ok(())
}
