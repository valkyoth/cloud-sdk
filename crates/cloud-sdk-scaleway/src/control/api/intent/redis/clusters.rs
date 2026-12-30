use super::*;

pub(super) fn scope(s: Subject<'_>) -> Result<()> {
    if s.account().project().is_some() {
        s.query("project_id").ok_or(ContractError::Scope)?;
    } else if s.account().organization().is_none() || s.query("organization_id").is_none() {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn password(part: &Part<'_>) -> Result<()> {
    // Local creation and rotation policy. Never copy into review evidence or diagnostics.
    let value = part.text()?;
    if value.len() > 4 * 63
        || !(12..=63).contains(&value.chars().count())
        || value.contains(char::is_control)
        || !value.contains(char::is_uppercase)
        || !value.contains(char::is_lowercase)
        || !value.bytes().any(|b| b.is_ascii_digit())
        || !value.bytes().any(|b| b.is_ascii_punctuation())
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn create(s: Subject<'_>, evidence: &RedisReview<'_>) -> Result<()> {
    password(s.get("password").ok_or(ContractError::Missing)?)?;
    let size = catalog::order(s, evidence)?;
    if !matches!(s.get("tls_enabled"), Some(Part::Bool(true))) {
        evidence.require(Effect::AllowPlaintext)?;
    }
    let public = endpoints::order(s, evidence, size)?;
    access::order(s, evidence, public)?;
    settings::order(s, evidence)
}

pub(super) fn patch(s: Subject<'_>, evidence: &RedisReview<'_>) -> Result<()> {
    if s.get("user_name").is_some() || s.get("password").is_some() {
        evidence.require(Effect::ChangeCredentials)?;
    }
    if let Some(secret) = s.get("password") {
        password(secret)?;
    }
    Ok(())
}

fn cluster(s: Subject<'_>, item: &Value) -> Result<()> {
    let identity = item.required("id")?;
    item.required("project_id")?;
    check_account(s.account(), item)?;
    equal(item.required("zone")?, zone(s)?.as_str())?;
    if let Some(srn) = item.get("srn")? {
        srn.with_text(|name| {
            let resource = Srn::parse(name).map_err(|_| ContractError::Value)?;
            resource
                .verify_scope(
                    s.destination.service(),
                    s.destination.locality(),
                    None,
                    "clusters",
                )
                .map_err(|_| ContractError::Scope)?;
            equal(identity, resource.resource_id())
        })??;
    }
    if item.get("password")?.is_some() {
        return Err(ContractError::Value);
    }
    for key in ["name", "version", "status"] {
        item.required(key)?.with_text(label)??;
    }
    if let Some(user) = item.get("user_name")? {
        user.with_text(label)??;
    }
    item.required("node_type")?.with_text(token)??;
    let size = validation::unsigned(item.required("cluster_size")?)?;
    if !(1..=6).contains(&size) {
        return Err(ContractError::Limit);
    }
    item.required("tls_enabled")?.boolean()?;
    if let (Some(a), Some(b)) = (
        timestamp(item, "created_at")?,
        timestamp(item, "updated_at")?,
    ) && a > b
    {
        return Err(ContractError::Combination);
    }
    for key in ["tags", "upgradable_versions"] {
        if let Some(list) = item.get(key)? {
            unique(list.array()?, None, 128)?;
        }
    }
    if let Some(entries) = item.get("acl_rules")? {
        access::rules(entries.array()?)?;
    }
    if let Some(entries) = item.get("cluster_settings")? {
        settings::settings(entries.array()?)?;
    }
    if let Some(entries) = item.get("endpoints")? {
        let ready = item.required("status")?.with_text(|x| x == "ready")?;
        endpoints::list(s, entries.array()?, size, ready)?;
    }
    Ok(())
}

fn match_tags(item: &Value, part: &Part<'_>, exact: bool) -> Result<()> {
    let expected = array(part)?;
    let tags = item.required("tags")?.array()?;
    if exact && expected.len() != tags.len()
        || !expected
            .iter()
            .all(|p| tags.iter().any(|tag| echo(tag, p).is_ok()))
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn read(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    if op == "GetCluster" {
        equal(data.required("id")?, text(s, "cluster_id")?)?;
        return cluster(s, data);
    }
    let items = data.required("clusters")?.array()?;
    unique(items, Some("id"), 100)?;
    for item in items {
        cluster(s, item)?;
        if let Some(part) = s.query("tags") {
            match_tags(item, part, false)?;
        }
        if let Some(part) = s.query("version") {
            echo(item.required("version")?, part)?;
        }
        if let Some(name) = s.query("name").map(Part::text).transpose()?
            && !item.required("name")?.with_text(|v| v.contains(name))?
        {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

fn changes(s: Subject<'_>, data: &Value) -> Result<()> {
    for key in ["name", "user_name", "node_type", "version", "cluster_size"] {
        if let Some(request) = s.get(key) {
            echo(data.required(key)?, request)?;
        }
    }
    if let Some(tags) = s.get("tags") {
        match_tags(data, tags, true)?;
    }
    if let Some(Part::Bool(enabled)) = s.get("tls_enabled")
        && data.required("tls_enabled")?.boolean()? != *enabled
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn changed(
    s: Subject<'_>,
    op: &str,
    data: &Value,
    evidence: &RedisReview<'_>,
) -> Result<()> {
    cluster(s, data)?;
    changes(s, data)?;
    if op == "CreateCluster" {
        endpoints::ordered(s, data)?;
        access::ordered(s, data)?;
        return settings::ordered(s, data);
    }
    let old = evidence.current()?;
    unchanged(old.get(Cluster::ID)?.required()?, data.required("id")?)?;
    for (field, key) in [
        (Cluster::NAME, "name"),
        (Cluster::VERSION, "version"),
        (Cluster::NODE_TYPE, "node_type"),
    ] {
        if s.get(key).is_none() {
            unchanged(old.get(field)?.required()?, data.required(key)?)?;
        }
    }
    if s.get("user_name").is_none()
        && let Presence::Value(name) = old.get(Cluster::USER_NAME)?
    {
        unchanged(name, data.required("user_name")?)?;
    }
    if s.get("cluster_size").is_none()
        && u64::from(old.get(Cluster::CLUSTER_SIZE)?.required()?)
            != validation::unsigned(data.required("cluster_size")?)?
        || old.get(Cluster::TLS_ENABLED)?.required()? != data.required("tls_enabled")?.boolean()?
    {
        return Err(ContractError::Scope);
    }
    if let Presence::Value(created) = old.get(Cluster::CREATED_AT)?
        && Some(created.inspect(Timestamp::parse)??) != timestamp(data, "created_at")?
    {
        return Err(ContractError::Scope);
    }
    if let Presence::Value(updated) = old.get(Cluster::UPDATED_AT)?
        && let Some(new) = timestamp(data, "updated_at")?
        && updated.inspect(Timestamp::parse)?? > new
    {
        return Err(ContractError::Scope);
    }
    // Neither maintenance nor ordinary PATCH grants access-list or
    // endpoint changes. Dynamic IPs may still change during migration.
    if !matches!(op, "DeleteCluster" | "DeleteAclRule") {
        access::preserved(data, &old)?;
    }
    if !matches!(op, "DeleteCluster" | "DeleteEndpoint") {
        endpoints::preserved(data, &old)?;
    }
    // A DELETE returns the cluster, not an empty 204. In particular the
    // standalone child routes must not return another cluster or child set.
    match op {
        "DeleteAclRule" => access::removed(s, data, &old),
        "DeleteEndpoint" => endpoints::removed(s, data, &old),
        "DeleteClusterSetting" => settings::removed(s, data, &old),
        "DeleteCluster" | "MigrateCluster" | "UpdateCluster" | "RenewClusterCertificate" => Ok(()),
        _ => Err(ContractError::Route),
    }
}
