use super::*;

// Only entries on the public list routes can return unavailable identity
// metadata as empty strings. Envelopes and scoped resources stay strict.
#[derive(Clone, Copy)]
enum Echo {
    Strict,
    ListedVersion,
    ListedType,
}

// Some envelopes do not normally carry scope. Never allow extra identity
// evidence to contradict the route, even when the schema omits it.
fn binding(s: Subject<'_>, item: &Value, policy: Echo) -> Result<()> {
    check_account(s.account(), item)?;
    if let Some(value) = item.get("region")? {
        let expected = region(s)?.as_str();
        let empty_ok = matches!(policy, Echo::ListedType);
        if !value.with_text(|v| v == expected || (empty_ok && v.is_empty()))? {
            return Err(ContractError::Scope);
        }
    }
    for key in ["cluster_id", "pool_id", "node_id"] {
        if let (Some(expected), Some(actual)) = (s.get(key), item.get(key)?) {
            echo(actual, expected)?;
        }
    }
    Ok(())
}

pub(super) fn resource(
    s: Subject<'_>,
    item: &Value,
    kind: &str,
    key: &str,
    path: Option<&str>,
) -> Result<()> {
    identified(s, item, kind, key, path, Echo::Strict)
}

fn identified(
    s: Subject<'_>,
    item: &Value,
    kind: &str,
    key: &str,
    path: Option<&str>,
    policy: Echo,
) -> Result<()> {
    binding(s, item, policy)?;
    item.required("region")?;
    let actual = item.required(key)?;
    if key == "id" {
        actual.with_text(id)??;
    } else {
        actual.with_text(file::key)??;
    }
    if let Some(path) = path
        && let Some(part) = s.path(path)
    {
        echo(actual, part)?;
    }
    if let Some(value) = item.get("srn")? {
        value.with_text(|v| {
            if v.is_empty() && matches!(policy, Echo::ListedVersion | Echo::ListedType) {
                return Ok(());
            }
            let srn = Srn::parse(v).map_err(|_| ContractError::Value)?;
            srn.verify_scope(
                s.destination.service(),
                s.destination.locality(),
                None,
                kind,
            )
            .map_err(|_| ContractError::Scope)?;
            equal(actual, srn.resource_id())
        })??;
    }
    if let Some(value) = input::find(s.fields, Location::Body, "name") {
        echo(item.required("name")?, value)?;
    }
    if let Some(value) = s.query("name") {
        let substring = value.text()?;
        if !item
            .required("name")?
            .with_text(|v| v.contains(substring))?
        {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

pub(super) fn unique(list: &[Value], i: usize, item: &Value, key: &str) -> Result<()> {
    item.required(key)?.with_text(|v| {
        for previous in list.iter().take(i) {
            if equal(previous.required(key)?, v).is_ok() {
                return Err(ContractError::Duplicate);
            }
        }
        Ok(())
    })?
}

pub(super) fn upgrade(s: Subject<'_>, item: &Value, pending: &str) -> Result<()> {
    let r = review(s)?;
    let version = item.required("version")?;
    if version.with_text(|v| Some(v) == r.current)?
        && item
            .required("status")?
            .with_text(|v| v == pending || matches!(v, "locked" | "warning"))?
    {
        return Ok(());
    }
    selected(s, "version", item, "version")
}

fn catalog(s: Subject<'_>, item: &Value, types: bool, policy: Echo) -> Result<()> {
    if types {
        identified(s, item, "cluster-types", "name", None, policy)?;
        item.required("availability")?.with_text(string)??;
        if !(1..=500).contains(&item.required("max_nodes")?.unsigned()?) {
            return Err(ContractError::Limit);
        }
        if let Some(duration) = optional(item, "commitment_delay")? {
            duration.with_text(|v| {
                if crate::wire::scalar::Duration::parse(v)?
                    < crate::wire::scalar::Duration::new(0, 0)?
                {
                    return Err(ContractError::Value);
                }
                Ok(())
            })??;
        }
    } else {
        identified(s, item, "versions", "name", Some("version_name"), policy)?;
        item.required("name")?.with_text(cluster::version)??;
        for key in [
            "available_cnis",
            "available_feature_gates",
            "available_admission_plugins",
        ] {
            if let Some(entries) = item.get(key)? {
                let items = entries.array()?;
                if items.len() > 512 {
                    return Err(ContractError::Limit);
                }
                for v in items {
                    v.with_text(string)??;
                }
            } else if key == "available_cnis" {
                return Err(ContractError::Missing);
            }
        }
        for key in ["available_kubelet_args", "additional_components"] {
            if let Some(entries) = item.get(key)? {
                let mut count = 0usize;
                output::visit(entries, |name, v| {
                    string(name)?;
                    count = count.saturating_add(1);
                    if count > 512 {
                        return Err(ContractError::Limit);
                    }
                    if key == "additional_components" {
                        v.required("version")?.with_text(string)??;
                    } else {
                        v.with_text(|v| bounded(v, 4096))??;
                    }
                    Ok(())
                })?;
            }
        }
    }
    Ok(())
}

fn child(s: Subject<'_>, op: &str, item: &Value, node: bool) -> Result<()> {
    let r = review(s)?;
    let parent = r.cluster.ok_or(ContractError::Scope)?;
    equal(item.required("cluster_id")?, parent.as_str())?;
    item.required("status")?.with_text(string)??;
    item.required("name")?.with_text(string)??;
    if let Some(error) = optional(item, "error_message")? {
        error.with_text(|v| {
            if v.len() > 16384 {
                Err(ContractError::Limit)
            } else {
                Ok(())
            }
        })??;
    }
    if node {
        resource(s, item, "nodes", "id", Some("node_id"))?;
        let pool = item.required("pool_id")?;
        pool.with_text(id)??;
        if let Some(expected) = r.pool {
            equal(pool, expected.as_str())?;
        }
        if let Some(value) = item.get("provider_id")? {
            value.with_text(|v| bounded(v, 1024))??;
        }
        selected(s, "status", item, "status")
    } else {
        resource(s, item, "pools", "id", Some("pool_id"))?;
        pool::response(s, op, item)
    }
}

fn record(s: Subject<'_>, op: &str, item: &Value) -> Result<()> {
    match op {
        "ListClusterTypes" => catalog(s, item, true, Echo::ListedType),
        "ListVersions" => catalog(s, item, false, Echo::ListedVersion),
        "ListClusterAvailableTypes" => catalog(s, item, true, Echo::Strict),
        "ListClusterAvailableVersions" | "GetVersion" => catalog(s, item, false, Echo::Strict),
        "ListClusters" | "GetCluster" | "CreateCluster" | "UpdateCluster" | "DeleteCluster"
        | "UpgradeCluster" | "SetClusterType" => {
            resource(s, item, "clusters", "id", Some("cluster_id"))?;
            cluster::response(s, op, item)
        }
        "ListNodes" | "GetNode" | "DeleteNode" | "RebootNode" | "ReplaceNode" => {
            child(s, op, item, true)
        }
        "ListPools"
        | "GetPool"
        | "CreatePool"
        | "DeletePool"
        | "UpdatePool"
        | "UpgradePool"
        | "SetPoolLabels"
        | "SetPoolTaints"
        | "SetPoolStartupTaints" => child(s, op, item, false),
        "ListUserData" => {
            // This read is only approved for key summaries, never file contents.
            output::visit(item, |key, value| {
                if key != "key" {
                    return Err(ContractError::Value);
                }
                value.with_text(file::key)?
            })?;
            item.required("key")?;
            Ok(())
        }
        _ => Err(ContractError::Route),
    }
}

pub(super) fn check(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        "GetClusterKubeConfig" | "GetUserData" => {
            binding(s, data, Echo::Strict)?;
            let r = review(s)?;
            for (key, expected) in [("cluster_id", r.cluster), ("pool_id", r.pool)] {
                if let Some(actual) = data.get(key)? {
                    equal(actual, expected.ok_or(ContractError::Scope)?.as_str())?;
                }
            }
            if let Some(value) = data.get("key")? {
                equal(value, text(s, "key")?.ok_or(ContractError::Scope)?)?;
            }
            return file::response(op == "GetClusterKubeConfig", data);
        }
        "ListClusterACLRules" | "AddClusterACLRules" | "SetClusterACLRules" => {
            binding(s, data, Echo::Strict)?;
            return access::response(s, data);
        }
        _ => {}
    }
    let (key, field, limit) = match op {
        "ListClusterTypes" => ("cluster_types", "name", 100),
        "ListClusterAvailableTypes" => ("cluster_types", "name", 256),
        "ListVersions" | "ListClusterAvailableVersions" => ("versions", "name", 256),
        "ListClusters" => ("clusters", "id", 100),
        "ListPools" => ("pools", "id", 100),
        "ListNodes" => ("nodes", "id", 100),
        "ListUserData" => ("user_data", "key", 256),
        _ => return record(s, op, data),
    };
    binding(s, data, Echo::Strict)?;
    let list = data.required(key)?.array()?;
    if list.len() > limit {
        return Err(ContractError::Limit);
    }
    if op == "ListClusterAvailableTypes"
        && validation::unsigned(data.required("total_count")?)?
            != u64::try_from(list.len()).map_err(|_| ContractError::Limit)?
    {
        return Err(ContractError::Value);
    }
    for (i, item) in list.iter().enumerate() {
        record(s, op, item)?;
        unique(list, i, item, field)?;
    }
    Ok(())
}
