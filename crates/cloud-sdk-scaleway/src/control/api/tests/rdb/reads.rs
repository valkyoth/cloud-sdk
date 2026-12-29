use super::*;

#[test]
fn regional_instance_and_replica_inventory() -> Result<()> {
    let details = instance().replace(r#""status""#,&format!(
        r#""endpoints":[{}],"upgradable_version":[{{"id":"{VERSION}","version":"16"}}],"status""#,endpoint()
    )).replace("ready","future_status");
    let out = get(
        GetInstance::request(DB)?,
        &format!("instances/{DB}"),
        &details,
    );
    let view = out.data()?;
    view.verify_rdb_key(id(KEY))?;
    assert_eq!(view.verify_rdb_key(id(VERSION)), Err(ContractError::Scope));
    assert!(
        view.get(Instance::STATUS)?
            .required()?
            .inspect(|s| s == "future_status")?
    );
    assert_eq!(
        view.get(Instance::VOLUME)?
            .required()?
            .get(Volume::SIZE)?
            .required()?,
        30_000_000_000
    );
    let settings = view.get(Instance::SETTINGS)?.required()?;
    let first = settings.iter().next().ok_or(ContractError::Missing)??;
    assert!(
        first
            .get(InstanceSetting::NAME)?
            .required()?
            .inspect(|s| s == "future_setting")?
    );

    let data = instance().replace(r#""status""#,&format!(
        r#""endpoint":{{"ip":"198.51.100.1","port":22245,"name":null}},"read_replicas":[{}],"maintenances":[{{"status":"pending","starts_at":"{START}","stops_at":"{END}"}}],"status""#,replica()
    ));
    let list = ListInstances::request()?
        .with(ListInstances::PROJECT_ID, PROJECT)?
        .with(ListInstances::TAGS, &["live", "blue"])?
        .with(ListInstances::NAME, "ord")?
        .with(ListInstances::HAS_MAINTENANCES, true)?
        .with(ListInstances::PAGE_SIZE, 2)?
        .with(ListInstances::PAGE, 1)?
        .with(ListInstances::ORDER_BY, "name_asc")?;
    let path = format!(
        "instances?tags=live&tags=blue&name=ord&order_by=name_asc&project_id={PROJECT}&has_maintenances=true&page=1&page_size=2"
    );
    let _ = get(list, &path, &page("instances", &data));
    let _ = get(
        GetEndpoint::request(ENDPOINT)?,
        &format!("endpoints/{ENDPOINT}"),
        &endpoint(),
    );
    let _ = get(
        GetReadReplica::request(REPLICA)?,
        &format!("read-replicas/{REPLICA}"),
        &replica(),
    );
    Ok(())
}

pub(super) fn node() -> &'static str {
    r#"{"name":"db-pro2-xxs","stock_status":"available","vcpus":2,"memory":"8589934592","region":"fr-par","disabled":false,"available_volume_types":[{"type":"sbs_5k","min_size":"10000000000","max_size":"18446744073709551615","chunk_size":"1000000000"}]}"#
}

#[test]
fn engine_constraints_and_node_types() -> Result<()> {
    let engine = r#"{"name":"PostgreSQL","region":"fr-par","logo_url":"https://assets.example.test/db.svg","versions":[{"version":"15","name":"PostgreSQL-15","available_settings":[{"name":"custom","property_type":"future_type","int_min":-5,"int_max":10,"float_min":0.1,"float_max":1.5}]}]}"#;
    let _ = get(
        ListDatabaseEngines::request()?
            .with(ListDatabaseEngines::NAME, "PostgreSQL")?
            .with(ListDatabaseEngines::VERSION, "15")?
            .with(ListDatabaseEngines::PAGE_SIZE, 100)?,
        "database-engines?name=PostgreSQL&version=15&page_size=100",
        &page("engines", engine),
    );
    let out = get(
        ListNodeTypes::request(false)?.with(ListNodeTypes::PAGE, 1)?,
        "node-types?include_disabled_types=false&page=1",
        &page("node_types", node()),
    );
    let nodes = out
        .data()?
        .get(ListNodeTypesResponse::NODE_TYPES)?
        .required()?;
    let node = nodes.iter().next().ok_or(ContractError::Missing)??;
    assert_eq!(node.get(NodeType::MEMORY)?.required()?, 8_589_934_592);
    public_node_constraints()
}

const NODE_PATH: &str =
    "/rdb/v1/regions/fr-par/node-types?include_disabled_types=false&page_size=3";
const NODE_PAGE: &str = r#"{"node_types":[
    {"name":"db-pro2-xxs","region":"fr-par","stock_status":"available","vcpus":2,
     "memory":"8589934592","disabled":false},
    {"name":"db-pro2-xs","region":"fr-par","stock_status":"available","vcpus":4,
     "memory":"17179869184","disabled":false,"volume_constraint":null,"is_bssd_compatible":false,
     "available_volume_types":[{"type":"sbs_5k","min_size":"10000000000","max_size":"100000000000"}]},
    {"name":"db-pro2-s","region":"fr-par","stock_status":"available","vcpus":8,
     "memory":"34359738368","disabled":false,"volume_constraint":{"min_size":100,"max_size":"200"}}
],"total_count":12}"#;

fn public_catalog() -> Case<'static> {
    Case {
        account: AccountScope::Unscoped,
        locality: Locality::Regional(Region::FrPar),
        intent: Intent::default(),
    }
}

#[test]
fn optional_page_is_omitted_not_sent_as_json_null() -> Result<()> {
    let cx = Case {
        locality: Locality::Regional(Region::NlAms),
        ..public_catalog()
    };
    let client = cx.client::<ListNodeTypes>(&[]);
    let request = ListNodeTypes::request(false)?;
    client
        .prepare(&request, cx.intent)?
        .inspect(|_, target, body| {
            assert_eq!(
                target,
                "/rdb/v1/regions/nl-ams/node-types?include_disabled_types=false"
            );
            assert!(body.is_none());
        })?;
    assert_eq!(
        request.with_null(ListNodeTypes::PAGE).err(),
        Some(ContractError::Value)
    );
    assert!(!ListNodeTypes::PAGE.nullable());
    Ok(())
}

fn public_node_constraints() -> Result<()> {
    let response = public_catalog().exchange(
        ListNodeTypes::request(false)?.with(ListNodeTypes::PAGE_SIZE, 3)?,
        Method::Get,
        NODE_PATH,
        None,
        NODE_PAGE,
    );
    assert_eq!(response.page().map(Page::count), Some(3));
    assert_eq!(response.page().and_then(Page::total), Some(12));
    let nodes = response
        .data()?
        .get(ListNodeTypesResponse::NODE_TYPES)?
        .required()?;
    let mut items = nodes.iter();
    let absent = items.next().ok_or(ContractError::Missing)??;
    let current = items.next().ok_or(ContractError::Missing)??;
    let legacy = items.next().ok_or(ContractError::Missing)??;
    assert!(matches!(
        absent.get(NodeType::VOLUME_CONSTRAINT)?,
        Presence::Absent
    ));
    assert!(matches!(
        current.get(NodeType::VOLUME_CONSTRAINT)?,
        Presence::Null
    ));
    let limit = legacy.get(NodeType::VOLUME_CONSTRAINT)?.required()?;
    assert_eq!(
        limit.get(NodeTypeVolumeConstraintSizes::MIN_SIZE)?,
        Presence::Value(100)
    );
    assert_eq!(
        limit.get(NodeTypeVolumeConstraintSizes::MAX_SIZE)?,
        Presence::Value(200)
    );
    Ok(())
}

#[test]
fn node_type_null_does_not_relax_other_volume_checks() -> Result<()> {
    let request = ListNodeTypes::request(false)?.with(ListNodeTypes::PAGE_SIZE, 3)?;
    for invalid in [
        NODE_PAGE.replace("null", "false"),
        NODE_PAGE.replace("null", "{}"),
        NODE_PAGE.replace("null", r#"{"max_size":10}"#),
        NODE_PAGE.replace("null", r#"{"min_size":1}"#),
        NODE_PAGE.replace("null", r#"{"min_size":null,"max_size":10}"#),
        NODE_PAGE.replace("null", r#"{"min_size":1,"max_size":null}"#),
        NODE_PAGE.replace(r#""max_size":"200""#, r#""max_size":99"#),
        NODE_PAGE.replace(
            r#""is_bssd_compatible":false"#,
            r#""is_bssd_compatible":null"#,
        ),
        NODE_PAGE.replace(r#""max_size":"100000000000""#, r#""max_size":1"#),
    ] {
        public_catalog().rejects_body(&request, NODE_PATH, &invalid);
    }
    Ok(())
}

#[test]
fn database_identity_acl_and_permissions() -> Result<()> {
    let out = get(
        ListDatabases::request(DB)?
            .with(ListDatabases::NAME, "shop")?
            .with(ListDatabases::MANAGED, false)?
            .with(ListDatabases::OWNER, "alice")?
            .with(ListDatabases::SKIP_SIZE_RETRIEVAL, false)?
            .with(ListDatabases::ORDER_BY, "size_desc")?
            .with(ListDatabases::PAGE, 1)?,
        &format!(
            "instances/{DB}/databases?name=shop&managed=false&owner=alice&order_by=size_desc&skip_size_retrieval=false&page=1"
        ),
        &page("databases", database()),
    );
    let rows = out
        .data()?
        .get(ListDatabasesResponse::DATABASES)?
        .required()?;
    let first = rows.iter().next().ok_or(ContractError::Missing)??;
    assert_eq!(
        first.get(Database::SIZE)?.required()?,
        9_007_199_254_740_993
    );
    let _ = get(
        ListUsers::request(DB)?
            .with(ListUsers::NAME, "alice")?
            .with(ListUsers::ORDER_BY, "is_admin_desc")?,
        &format!("instances/{DB}/users?name=alice&order_by=is_admin_desc"),
        &page("users", user()),
    );
    let _ = get(
        ListPrivileges::request(DB)?
            .with(ListPrivileges::DATABASE_NAME, "shop")?
            .with(ListPrivileges::USER_NAME, "alice")?
            .with(ListPrivileges::PAGE_SIZE, 1)?,
        &format!("instances/{DB}/privileges?page_size=1&database_name=shop&user_name=alice"),
        &page(
            "privileges",
            &privilege().replace("readonly", "future_permission"),
        ),
    );
    let _ = get(
        ListInstanceACLRules::request(DB)?.with(ListInstanceACLRules::PAGE, 1)?,
        &format!("instances/{DB}/acls?page=1"),
        &page("rules", rule()),
    );
    Ok(())
}

#[test]
fn backup_and_snapshot_lists() -> Result<()> {
    let list = ListDatabaseBackups::request()?
        .with(ListDatabaseBackups::NAME, "nightly")?
        .with(ListDatabaseBackups::INSTANCE_ID, DB)?
        .with(ListDatabaseBackups::PROJECT_ID, PROJECT)?
        .with(ListDatabaseBackups::PAGE_SIZE, 1)?;
    let result = get(
        list,
        &format!("backups?name=nightly&instance_id={DB}&project_id={PROJECT}&page_size=1"),
        &page("database_backups", &backup()),
    );
    let rows = result
        .data()?
        .get(ListDatabaseBackupsResponse::DATABASE_BACKUPS)?
        .required()?;
    let first = rows.iter().next().ok_or(ContractError::Missing)??;
    assert_eq!(first.get(DatabaseBackup::SIZE)?.required()?, u64::MAX);
    let _ = get(
        ListSnapshots::request()?
            .with(ListSnapshots::ORDER_BY, "expires_at_asc")?
            .with(ListSnapshots::INSTANCE_ID, DB)?
            .with(ListSnapshots::PROJECT_ID, PROJECT)?,
        &format!("snapshots?order_by=expires_at_asc&instance_id={DB}&project_id={PROJECT}"),
        &page("snapshots", &snapshot()),
    );
    let snapshot = get(
        GetSnapshot::request(SNAPSHOT)?,
        &format!("snapshots/{SNAPSHOT}"),
        &snapshot(),
    );
    assert_eq!(snapshot.data()?.get(Snapshot::SIZE)?, Presence::Null);
    Ok(())
}
