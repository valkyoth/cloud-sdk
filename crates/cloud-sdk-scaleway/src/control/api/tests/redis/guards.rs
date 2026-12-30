use super::*;
use crate::identity::Region;
use ContractError::{
    Combination, Duplicate, Intent as Denied, Limit, Missing, Scope, Value as Invalid,
};

#[test]
fn management_does_not_infer_a_regional_route_or_silently_widen_scope() -> Result<()> {
    for zone in [
        Zone::FrPar1,
        Zone::FrPar2,
        Zone::NlAms1,
        Zone::NlAms2,
        Zone::PlWaw1,
        Zone::PlWaw2,
    ] {
        assert!(GetCluster::route(Locality::Zonal(zone)).is_ok());
    }
    for locality in [
        Locality::Global,
        Locality::Regional(Region::FrPar),
        Locality::Zonal(Zone::FrPar3),
    ] {
        assert!(GetCluster::route(locality).is_err());
        assert!(ListClusterVersions::route(locality).is_err());
        assert!(SetEndpoints::route(locality).is_err());
    }
    let cx = case();
    cx.rejects(&ListClusters::request()?, Scope);
    cx.rejects(
        &ListClusters::request()?.with(ListClusters::ORGANIZATION_ID, ORG)?,
        Scope,
    );
    cx.rejects(
        &ListClusters::request()?.with(ListClusters::PROJECT_ID, OTHER)?,
        Scope,
    );
    Case {
        account: org(),
        ..cx
    }
    .rejects(&GetCluster::request(ID)?, Scope);
    Case {
        intent: Intent::default(),
        ..cx
    }
    .rejects(&GetCluster::request(ID)?, Denied);
    cx.rejects(
        &ListClusters::request()?
            .with(ListClusters::PROJECT_ID, PROJECT)?
            .with(ListClusters::TAGS, &["x", "x"])?,
        Duplicate,
    );
    cx.rejects(
        &ListNodeTypes::request(false)?.with(ListNodeTypes::PAGE, 0)?,
        Invalid,
    );
    cx.rejects(
        &ListClusterVersions::request(false, false, false)?
            .with(ListClusterVersions::PAGE_SIZE, 101)?,
        Limit,
    );
    Ok(())
}

#[test]
fn reviews_do_not_survive_other_decisions_or_transfer_to_other_clusters() -> Result<()> {
    let observed = read(&cluster())?;
    let request = UpdateCluster::request(ID)?.with(UpdateCluster::NAME, "new")?;
    let valid = RedisReview::for_cluster::<UpdateCluster>(&observed);
    let change = approved(&valid);
    Case {
        intent: change.intent.accept_contract(),
        ..case()
    }
    .rejects(&request, Denied);
    Case {
        intent: change.intent.redis(&RedisReview::default()),
        ..case()
    }
    .rejects(&request, Denied);
    approved(&RedisReview::for_cluster::<DeleteCluster>(&observed)).rejects(&request, Denied);
    change.rejects(
        &UpdateCluster::request(OTHER)?.with(UpdateCluster::NAME, "new")?,
        Scope,
    );
    let other = AccountScope::Project(ok(ProjectId::new(OTHER)));
    Case {
        account: other,
        ..change
    }
    .rejects(&request, Scope);
    Case {
        locality: Locality::Zonal(Zone::NlAms1),
        ..change
    }
    .rejects(&request, Scope);
    for status in [
        "locked",
        "error",
        "provisioning",
        "configuring",
        "future_status",
    ] {
        let stale = read(&cluster().replace("ready", status))?;
        approved(&RedisReview::for_cluster::<UpdateCluster>(&stale)).rejects(&request, Denied);
    }
    change.rejects(&UpdateCluster::request(ID)?, Missing);
    change.rejects(
        &UpdateCluster::request(ID)?.with_null(UpdateCluster::PASSWORD)?,
        Invalid,
    );
    change.rejects(
        &UpdateCluster::request(ID)?.with_null(UpdateCluster::TAGS)?,
        Invalid,
    );
    for password in [
        sample_password(0),
        " ".repeat(3),
        format!("{}\n{}", sample_password(4), sample_password(5)),
    ] {
        approved(&valid.effects(&[ChangeCredentials])).rejects(
            &UpdateCluster::request(ID)?.with(UpdateCluster::PASSWORD, &password)?,
            Invalid,
        );
    }
    Ok(())
}

#[test]
fn avoid_unsupported_topology_ambiguous_migration_and_implicit_plaintext() -> Result<()> {
    let old = read(&cluster())?;
    let engines = versions()?;
    let nodes = catalog(stock())?;
    let order = create(&engines, &nodes).effects(&[WidenAcl, PublicEndpoint]);
    let cx = approved(&order);
    let password = sample_password(12);
    let new = |size| CreateCluster::request(PROJECT, VERSION, SKU, "cache-user", &password, size);
    cx.rejects(&new(3)?, Denied);
    cx.rejects(&new(3)?.with(CreateCluster::TLS_ENABLED, false)?, Denied);
    for size in [-1, 0, 7, i32::MAX] {
        cx.rejects(&new(size)?.with(CreateCluster::TLS_ENABLED, true)?, Limit);
    }
    let make = new(3)?.with(CreateCluster::TLS_ENABLED, true)?;
    let wrong = RedisReview::create(ok(ProjectId::new(OTHER)), Zone::FrPar1);
    approved(&wrong).rejects(&make, Scope);
    let missing = RedisReview::create(ok(ProjectId::new(PROJECT)), Zone::FrPar1);
    approved(&missing).rejects(&make, Denied);
    for stock in [
        stock().replace("available", "out_of_stock"),
        stock().replace("available", "unknown"),
        stock().replace(r#""beta":false"#, r#""beta":true"#),
    ] {
        let observed = catalog(&stock)?;
        approved(&order.nodes(&observed)).rejects(&make, Denied);
    }
    let migrate = RedisReview::for_cluster::<MigrateCluster>(&old)
        .versions(&engines)
        .nodes(&nodes)
        .effects(&[ScaleWithoutRenewal]);
    let cx = approved(&migrate);
    let request = || MigrateCluster::request(ID);
    cx.rejects(&request()?, Combination);
    cx.rejects(&request()?.with_null(MigrateCluster::VERSION)?, Invalid);
    cx.rejects(
        &request()?
            .with(MigrateCluster::VERSION, "7.2.0")?
            .with(MigrateCluster::CLUSTER_SIZE, 4)?,
        Combination,
    );
    cx.rejects(
        &request()?.with(MigrateCluster::VERSION, "7.0.5")?,
        Combination,
    );
    cx.rejects(
        &request()?.with(MigrateCluster::VERSION, "99.0")?,
        Combination,
    );
    cx.rejects(
        &request()?.with(MigrateCluster::NODE_TYPE, SKU)?,
        Combination,
    );
    cx.rejects(
        &request()?.with(MigrateCluster::CLUSTER_SIZE, 2)?,
        Combination,
    );
    let unsupported = read(&cluster().replace(r#"["7.2.0"]"#, "[]"))?;
    approved(&RedisReview::for_cluster::<MigrateCluster>(&unsupported).versions(&engines)).rejects(
        &request()?.with(MigrateCluster::VERSION, "7.2.0")?,
        Combination,
    );
    for count in [1, 2] {
        let prior =
            read(&cluster().replace(r#""cluster_size":3"#, &format!(r#""cluster_size":{count}"#)))?;
        approved(
            &RedisReview::for_cluster::<MigrateCluster>(&prior).effects(&[ScaleWithoutRenewal]),
        )
        .rejects(
            &request()?.with(MigrateCluster::CLUSTER_SIZE, 3)?,
            Combination,
        );
    }
    Ok(())
}

#[test]
fn catalog_lookups_are_not_interchangeable_across_zones_or_pages() -> Result<()> {
    let old = read(&cluster())?;
    let request = MigrateCluster::request(ID)?.with(MigrateCluster::NODE_TYPE, "RED1-small")?;
    let review = RedisReview::for_cluster::<MigrateCluster>(&old);
    let primary = catalog(stock())?;
    let stale = catalog(&stock().replace("1073741824", "536870912"))?;
    approved(&review.nodes(&primary).previous_nodes(&stale)).rejects(&request, Combination);
    let smaller = catalog(&stock().replace("2147483648", "536870912"))?;
    approved(&review.nodes(&smaller)).rejects(&request, Combination);
    let remote = Case {
        locality: Locality::Zonal(Zone::NlAms1),
        ..inventory()
    }
    .exchange(
        ListNodeTypes::request(false)?,
        Method::Get,
        "/redis/v1/zones/nl-ams-1/node-types?include_disabled_types=false",
        None,
        &stock().replace("fr-par-1", "nl-ams-1"),
    );
    approved(&review.nodes(&remote)).rejects(&request, Scope);
    let target = inventory().exchange(
        ListNodeTypes::request(false)?
            .with(ListNodeTypes::PAGE, 2)?
            .with(ListNodeTypes::PAGE_SIZE, 1)?,
        Method::Get,
        &format!("{BASE}/node-types?include_disabled_types=false&page=2&page_size=1"),
        None,
        concat!(
            r#"{"node_types":[{"name":"RED1-small","zone":"fr-par-1","stock_status":"available","#,
            r#""vcpus":4,"memory":"2147483648","disabled":false,"beta":false}],"total_count":2}"#
        ),
    );
    approved(&review.nodes(&target)).rejects(&request, Combination);
    let across = review.nodes(&target).previous_nodes(&primary);
    let _ = approved(&across).exchange(
        request,
        Method::Post,
        &format!("{BASE}/clusters/{ID}/migrate"),
        Some(r#"{"node_type":"RED1-small"}"#),
        &cluster().replace(SKU, "RED1-small"),
    );
    Ok(())
}

#[test]
fn catalogs_reject_inconsistent_capacity_disabled_types_and_invalid_setting_ranges() -> Result<()> {
    for invalid in [
        stock().replace("1073741824", "0"),
        stock().replace(r#""vcpus":2"#, r#""vcpus":0"#),
        stock().replace("RED1-small", SKU),
        stock().replace("fr-par-1", "fr-par-2"),
        stock().replace(r#""disabled":false"#, r#""disabled":true"#),
    ] {
        inventory().rejects_body(
            &ListNodeTypes::request(false)?,
            &format!("{BASE}/node-types?include_disabled_types=false"),
            &invalid,
        );
    }
    for invalid in [
        version_list().replace("86400", "-1"),
        version_list().replace("7.2.0", VERSION),
        version_list().replace("fr-par-1", "fr-par-2"),
        version_list().replace("appendonly", "timeout"),
        version_list().replace("null", r#""2023-08-14T00:00:00Z""#),
    ] {
        inventory().rejects_body(&ListClusterVersions::request(false,false,false)?,
            &format!("{BASE}/cluster-versions?include_disabled=false&include_beta=false&include_deprecated=false"),&invalid);
    }
    Ok(())
}
