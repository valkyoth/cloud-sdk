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
