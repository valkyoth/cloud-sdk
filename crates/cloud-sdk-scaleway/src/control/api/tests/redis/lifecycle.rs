use super::*;

fn order(password: &str) -> Result<Record<'_, CreateCluster>> {
    CreateCluster::request(PROJECT, VERSION, SKU, "cache-user", password, 3)?
        .with(CreateCluster::NAME, "cache")?
        .with(CreateCluster::TLS_ENABLED, true)
}

#[test]
fn split_public_acl_requires_widening_approval_on_create() -> Result<()> {
    let versions = versions()?;
    let nodes = catalog(stock())?;
    let base = create(&versions, &nodes);
    let first = ACLRuleSpec::object()?.with(ACLRuleSpec::IP_CIDR, "128.0.0.0/1")?;
    let second = ACLRuleSpec::object()?.with(ACLRuleSpec::IP_CIDR, "0.0.0.0/1")?;
    let rules = [&first, &second];
    let password = sample_password(12);
    let request = order(&password)?.with(CreateCluster::ACL_RULES, &rules)?;
    approved(&base.effects(&[PublicEndpoint])).rejects(&request, ContractError::Intent);
    let review = base.effects(&[PublicEndpoint, WidenAcl]);
    let case = approved(&review);
    let _ = case
        .client::<CreateCluster>(&[])
        .prepare(&request, case.intent)?;
    Ok(())
}

#[test]
fn password_policy_applies_to_creation_and_rotation() -> Result<()> {
    let versions = versions()?;
    let nodes = catalog(stock())?;
    let new = create(&versions, &nodes).effects(&[PublicEndpoint, WidenAcl]);
    let old = read(&cluster())?;
    let rotate = RedisReview::for_cluster::<UpdateCluster>(&old).effects(&[ChangeCredentials]);
    let valid = sample_password(12);
    for value in [
        sample_password(1),
        sample_password(11),
        sample_password(64),
        valid.to_ascii_lowercase(),
        valid.to_ascii_uppercase(),
        valid.replace(|c: char| c.is_ascii_digit(), "a"),
        valid.replace(|c: char| c.is_ascii_punctuation(), "a"),
        format!("{valid}\n"),
    ] {
        approved(&new).rejects(&order(&value)?, ContractError::Value);
        approved(&rotate).rejects(
            &UpdateCluster::request(ID)?.with(UpdateCluster::PASSWORD, &value)?,
            ContractError::Value,
        );
    }
    for value in [valid, format!("{}\u{00e9}", sample_password(62))] {
        let case = approved(&new);
        let _ = case
            .client::<CreateCluster>(&[])
            .prepare(&order(&value)?, case.intent)?;
        let patch = UpdateCluster::request(ID)?.with(UpdateCluster::PASSWORD, &value)?;
        let case = approved(&rotate);
        let _ = case
            .client::<UpdateCluster>(&[])
            .prepare(&patch, case.intent)?;
    }
    Ok(())
}

#[test]
fn create_requires_a_catalog_selection_and_handles_the_default_public_endpoint() -> Result<()> {
    let versions = versions()?;
    let nodes = catalog(stock())?;
    let base = create(&versions, &nodes);
    let password = sample_password(12);
    let request = order(&password)?;
    approved(&base).rejects(&request, ContractError::Intent);
    approved(&base.effects(&[PublicEndpoint])).rejects(&request, ContractError::Intent);
    let evidence = base.effects(&[PublicEndpoint, WidenAcl]);
    let body = format!(
        concat!(
            r#"{{"project_id":"{}","name":"cache","version":"7.0.5","node_type":"RED1-micro","#,
            r#""user_name":"cache-user","password":"{}","cluster_size":3,"tls_enabled":true}}"#
        ),
        PROJECT, password
    );
    assert_eq!(format!("{request:?}"), "Record([redacted])");
    let _ = approved(&evidence).exchange(
        request,
        Method::Post,
        &format!("{BASE}/clusters"),
        Some(&body),
        &cluster(),
    );
    Ok(())
}

#[test]
fn explicit_acl_and_settings_are_nested_on_the_paid_order() -> Result<()> {
    let versions = versions()?;
    let nodes = catalog(stock())?;
    let evidence = create(&versions, &nodes).effects(&[PublicEndpoint]);
    let rule = ACLRuleSpec::object()?
        .with(ACLRuleSpec::DESCRIPTION, "office")?
        .with(ACLRuleSpec::IP_CIDR, "192.0.2.0/24")?;
    let timeout = ClusterSettingInput::object()?
        .with(ClusterSettingInput::NAME, "timeout")?
        .with(ClusterSettingInput::VALUE, "60")?;
    let public = EndpointSpecPublicNetworkSpec::object()?;
    let endpoint = EndpointSpec::object()?.with(EndpointSpec::PUBLIC_NETWORK, &public)?;
    let specs = [&endpoint];
    let rules = [&rule];
    let settings = [&timeout];
    let password = sample_password(12);
    let request = CreateCluster::request(PROJECT, VERSION, SKU, "cache-user", &password, 3)?
        .with(CreateCluster::NAME, "cache")?
        .with(CreateCluster::TAGS, &["cache", "tier 2"])?
        .with(CreateCluster::ACL_RULES, &rules)?
        .with(CreateCluster::ENDPOINTS, &specs)?
        .with(CreateCluster::TLS_ENABLED, true)?
        .with(CreateCluster::CLUSTER_SETTINGS, &settings)?;
    let body = format!(
        concat!(
            r#"{{"project_id":"{}","name":"cache","version":"7.0.5","tags":["cache","tier 2"],"#,
            r#""node_type":"RED1-micro","user_name":"cache-user","password":"{}","cluster_size":3,"#,
            r#""acl_rules":[{{"ip_cidr":"192.0.2.0/24","description":"office"}}],"endpoints":[{{"public_network":{{}}}}],"#,
            r#""tls_enabled":true,"cluster_settings":[{}]}}"#
        ),
        PROJECT, password, CURRENT
    );
    let _ = approved(&evidence).exchange(
        request,
        Method::Post,
        &format!("{BASE}/clusters"),
        Some(&body),
        &cluster(),
    );
    Ok(())
}

#[test]
fn credential_change_and_deletion_cannot_share_approval() -> Result<()> {
    let old = read(&cluster())?;
    let review = RedisReview::for_cluster::<UpdateCluster>(&old);
    let password = sample_password(19);
    let patch = UpdateCluster::request(ID)?
        .with(UpdateCluster::TAGS, &[])?
        .with(UpdateCluster::NAME, "new")?
        .with(UpdateCluster::USER_NAME, "new-user")?
        .with(UpdateCluster::PASSWORD, &password)?;
    let path = format!("{BASE}/clusters/{ID}");
    approved(&review).rejects(&patch, ContractError::Intent);
    let evidence = review.effects(&[ChangeCredentials]);
    let response = cluster()
        .replace(r#""name":"cache""#, r#""name":"new""#)
        .replace("cache-user", "new-user")
        .replace(r#"["cache","tier 2"]"#, "[]");
    let _ = approved(&evidence).exchange(
        patch,
        Method::Patch,
        &path,
        Some(&format!(
            r#"{{"name":"new","tags":[],"user_name":"new-user","password":"{password}"}}"#
        )),
        &response,
    );
    let delete = DeleteCluster::request(ID)?;
    approved(&evidence).rejects(&delete, ContractError::Intent);
    let review = RedisReview::for_cluster::<DeleteCluster>(&old);
    approved(&review).rejects(&delete, ContractError::Intent);
    let _ = approved(&review.effects(&[DataLoss])).exchange(
        delete,
        Method::Delete,
        &path,
        None,
        &cluster().replace("ready", "deleting"),
    );
    Ok(())
}

#[test]
fn version_vertical_and_horizontal_migrations_are_exclusive() -> Result<()> {
    let old = read(&cluster())?;
    let evidence = RedisReview::for_cluster::<MigrateCluster>(&old);
    let versions = versions()?;
    let nodes = catalog(stock())?;
    let path = format!("{BASE}/clusters/{ID}/migrate");
    let _ = approved(&evidence.versions(&versions)).exchange(
        MigrateCluster::request(ID)?.with(MigrateCluster::VERSION, "7.2.0")?,
        Method::Post,
        &path,
        Some(r#"{"version":"7.2.0"}"#),
        &cluster()
            .replace(VERSION, "7.2.0")
            .replace(r#"["7.2.0"]"#, "[]"),
    );
    let _ = approved(&evidence.nodes(&nodes)).exchange(
        MigrateCluster::request(ID)?.with(MigrateCluster::NODE_TYPE, "RED1-small")?,
        Method::Post,
        &path,
        Some(r#"{"node_type":"RED1-small"}"#),
        &cluster().replace(SKU, "RED1-small"),
    );
    let request = MigrateCluster::request(ID)?.with(MigrateCluster::CLUSTER_SIZE, 4)?;
    approved(&evidence).rejects(&request, ContractError::Intent);
    let _ = approved(&evidence.effects(&[ScaleWithoutRenewal])).exchange(
        request,
        Method::Post,
        &path,
        Some(r#"{"cluster_size":4}"#),
        &cluster().replace(r#""cluster_size":3"#, r#""cluster_size":4"#),
    );
    Ok(())
}
