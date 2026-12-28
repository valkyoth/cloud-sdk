use super::*;

#[test]
fn no_cross_region_or_broad_list() -> Result<()> {
    let cx = regional();
    cx.rejects(&ListInstances::request()?, ContractError::Scope);
    cx.rejects(
        &ListDatabaseBackups::request()?.with(ListDatabaseBackups::ORGANIZATION_ID, ORG)?,
        ContractError::Scope,
    );
    cx.rejects(
        &ListSnapshots::request()?.with(ListSnapshots::PROJECT_ID, DB)?,
        ContractError::Scope,
    );
    cx.rejects(&GetInstance::request("bad")?, ContractError::Value);
    cx.rejects(
        &ListUsers::request(DB)?.with(ListUsers::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    cx.rejects(
        &ListInstances::request()?
            .with(ListInstances::PROJECT_ID, PROJECT)?
            .with(ListInstances::TAGS, &["live", "live"])?,
        ContractError::Duplicate,
    );
    let plain = Case {
        intent: Intent::default(),
        ..cx
    };
    plain.rejects(&GetInstanceCertificate::request(DB)?, ContractError::Intent);
    plain.rejects(&GetDatabaseBackup::request(BACKUP)?, ContractError::Intent);
    plain.rejects(
        &ListInstanceLogsDetails::request(DB)?,
        ContractError::Intent,
    );
    plain.rejects(&ListPrivileges::request(DB)?, ContractError::Intent);
    assert!(GetInstance::route(Locality::Global).is_err());
    assert!(GetInstance::route(Locality::Regional(Region::ItMil)).is_err());
    Ok(())
}

#[test]
fn contradictory_instance_owner_key_state_and_children_fail() -> Result<()> {
    let cx = regional();
    let req = GetInstance::request(DB)?;
    let path = format!("{BASE}/instances/{DB}");
    for data in [
        instance().replace(DB, REPLICA),
        instance().replace(PROJECT, DB),
        instance().replace(ORG, DB),
        instance().replace("fr-par", "nl-ams"),
        instance().replace(KEY, "invalid"),
        instance().replace("true", "false"),
        instance().replace("30000000000", "18446744073709551616"),
        instance().replace("ready", ""),
        instance().replace(r#""status""#, r#""password":"unexpected","status""#),
        instance().replace(
            r#""status""#,
            &format!(
                r#""read_replicas":[{}],"status""#,
                replica().replace(DB, ENDPOINT)
            ),
        ),
        instance().replace(
            r#""status""#,
            &format!(r#""endpoints":[{0},{0}],"status""#, endpoint()),
        ),
        instance().replace(
            r#""status""#,
            r#""is_ha_cluster":true,"high_availability_mode":"disabled","status""#,
        ),
    ] {
        cx.rejects_body(&req, &path, &data);
    }
    for data in [
        endpoint().replace(ENDPOINT, DB),
        endpoint().replace("5432", "65536"),
        endpoint().replace("fr-par-1", "nl-ams-1"),
        endpoint().replace("10.1.0.2/24", "10.1.0.3/24"),
        endpoint().replace(r#""port""#, r#""hostname":"other.example.test","port""#),
        endpoint().replace(r#""port""#, r#""direct_access":{},"port""#),
    ] {
        cx.rejects_body(
            &GetEndpoint::request(ENDPOINT)?,
            &format!("{BASE}/endpoints/{ENDPOINT}"),
            &data,
        );
    }
    cx.rejects_body(
        &GetReadReplica::request(REPLICA)?,
        &format!("{BASE}/read-replicas/{REPLICA}"),
        &replica().replace("direct_access", "load_balancer"),
    );
    Ok(())
}

#[test]
fn reject_conflicting_filters_sizes_and_pagination() -> Result<()> {
    let cx = regional();
    let list = ListSnapshots::request()?
        .with(ListSnapshots::INSTANCE_ID, DB)?
        .with(ListSnapshots::PROJECT_ID, PROJECT)?;
    let path = format!("{BASE}/snapshots?instance_id={DB}&project_id={PROJECT}");
    for data in [
        page("snapshots", &snapshot().replace(DB, REPLICA)),
        page("snapshots", &snapshot()).replace("count\":1", "count\":0"),
        format!(r#"{{"snapshots":[{0},{0}],"total_count":2}}"#, snapshot()),
    ] {
        cx.rejects_body(&list, &path, &data);
    }
    let req = ListDatabases::request(DB)?.with(ListDatabases::SKIP_SIZE_RETRIEVAL, true)?;
    cx.rejects_body(
        &req,
        &format!("{BASE}/instances/{DB}/databases?skip_size_retrieval=true"),
        &page("databases", database()),
    );
    let req = ListPrivileges::request(DB)?.with(ListPrivileges::USER_NAME, "alice")?;
    cx.rejects_body(
        &req,
        &format!("{BASE}/instances/{DB}/privileges?user_name=alice"),
        &page("privileges", &privilege().replace("alice", "bob")),
    );
    for data in [
        reads::node().replace("false", "true"),
        reads::node().replace("18446744073709551615", "1"),
    ] {
        cx.rejects_body(
            &ListNodeTypes::request(false)?,
            &format!("{BASE}/node-types?include_disabled_types=false"),
            &page("node_types", &data),
        );
    }
    Ok(())
}
