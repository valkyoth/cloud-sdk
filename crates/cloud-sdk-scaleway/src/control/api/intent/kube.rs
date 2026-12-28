//! Regional Kubernetes control plane. No native Kubernetes requests.

use super::*;
use crate::identity::{Region, ResourceId, ResourceName, Srn, Zone};
use crate::wire::json::Kind;

mod access;
mod cluster;
mod config;
mod file;
mod lifecycle;
mod pool;
mod result;
mod review;
mod settings;

pub use access::KubeAcl;
pub use lifecycle::KubeState;
pub use pool::KubePool;
pub use review::KubeReview;

fn action(spec: &Spec) -> Result<&'static str> {
    spec.key
        .strip_prefix("k8s/v1/Api/")
        .ok_or(ContractError::Route)
}

fn region(s: Subject<'_>) -> Result<Region> {
    let Locality::Regional(region) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    Ok(region)
}

fn review(s: Subject<'_>) -> Result<&KubeReview<'_>> {
    let Approval::Kube(evidence) = s.intent.approval else {
        return Err(ContractError::Intent);
    };
    Ok(evidence)
}

fn text<'a>(s: Subject<'a>, key: &str) -> Result<Option<&'a str>> {
    s.get(key).map(Part::text).transpose()
}

fn yes(s: Subject<'_>, key: &str) -> bool {
    matches!(s.get(key), Some(Part::Bool(true)))
}

fn number(s: Subject<'_>, key: &str) -> Result<Option<u32>> {
    s.get(key)
        .map(|p| u32::try_from(p.integer()?).map_err(|_| ContractError::Value))
        .transpose()
}

fn object<'a>(s: Subject<'a>, p: &Part<'a>) -> Result<Subject<'a>> {
    let Part::Object(fields) = p else {
        return Err(ContractError::Value);
    };
    Ok(Subject { fields, ..s })
}

fn bounded(value: &str, limit: usize) -> Result<()> {
    if value.len() > limit {
        return Err(ContractError::Limit);
    }
    if value.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn string(value: &str) -> Result<()> {
    bounded(value, 1024)?;
    if value.trim().is_empty() {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn id(value: &str) -> Result<()> {
    ResourceId::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn fields(s: Subject<'_>) -> Result<()> {
    for pair in s.fields {
        let key = pair.field.name;
        match &pair.part {
            Part::Null => return Err(ContractError::Value),
            Part::Object(items) => {
                if items.is_empty() {
                    return Err(ContractError::Missing);
                }
                fields(Subject { fields: items, ..s })?;
            }
            Part::Text(value) if key == "key" && pair.field.location == Location::Path => {
                file::key(value)?
            }
            Part::Text(value) if key.ends_with("_id") && key != "client_id" => id(value)?,
            Part::Text(value)
                if matches!(
                    key,
                    "value" | "description" | "username_prefix" | "groups_prefix"
                ) =>
            {
                bounded(value, 4096)?
            }
            Part::Text(value) => string(value)?,
            Part::Array(items) => {
                if items.len() > 256 {
                    return Err(ContractError::Limit);
                }
                for (i, p) in items.iter().enumerate() {
                    if let Part::Object(..) = p {
                        fields(object(s, p)?)?;
                    } else {
                        let value = p.text()?;
                        string(value)?;
                        if items.iter().take(i).any(|p| p.text() == Ok(value)) {
                            return Err(ContractError::Duplicate);
                        }
                    }
                }
            }
            Part::Map(entries) if entries.len() > 256 => return Err(ContractError::Limit),
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let op = action(spec)?;
    region(s)?;
    fields(s)?;
    match op {
        "ListVersions" | "ListClusterTypes" => return Ok(()),
        "GetVersion" => {
            return cluster::version(text(s, "version_name")?.ok_or(ContractError::Missing)?)
                .map(|_| ());
        }
        "ListClusters" => {
            let scoped = if s.account().project().is_some() {
                s.query("project_id").is_some()
            } else {
                s.query("organization_id").is_some()
            };
            if !scoped {
                return Err(ContractError::Scope);
            }
            return Ok(());
        }
        _ => {}
    }
    let project = s.account().project().ok_or(ContractError::Scope)?;
    // Provider IDs and diagnostic messages can identify infrastructure.
    if matches!(
        op,
        "ListNodes" | "GetNode" | "RebootNode" | "DeleteNode" | "ReplaceNode"
    ) && !intent.sensitive
    {
        return Err(ContractError::Intent);
    }
    if op == "GetCluster" {
        return Ok(());
    }
    if op == "CreateCluster"
        && s.get("organization_id").is_some()
        && s.account().organization().map(|org| org.as_str()) != Some(project.as_str())
    {
        return Err(ContractError::Scope);
    }
    if spec.method == Method::Patch && !s.fields.iter().any(|f| f.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    let Approval::Kube(r) = intent.approval else {
        return Err(ContractError::Intent);
    };
    r.check(s, spec, op)?;
    match op {
        "AddClusterACLRules" | "SetClusterACLRules" => access::request(s, op, r),
        "CreateCluster" | "UpdateCluster" | "UpgradeCluster" | "SetClusterType" | "UpgradePool" => {
            cluster::request(s, op, r)
        }
        "CreatePool" | "UpdatePool" => pool::request(s, op, r),
        "SetPoolLabels" | "SetPoolTaints" | "SetPoolStartupTaints" => settings::request(s, r),
        "DeleteACLRule"
        | "DeleteCluster"
        | "ListClusterACLRules"
        | "ListClusterAvailableTypes"
        | "ListClusterAvailableVersions"
        | "GetClusterKubeConfig"
        | "ListNodes"
        | "ListPools"
        | "ResetClusterAdminToken"
        | "DeleteNode"
        | "GetNode"
        | "RebootNode"
        | "ReplaceNode"
        | "DeletePool"
        | "GetPool"
        | "ListUserData"
        | "GetUserData" => Ok(()),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    result::check(s, action(spec)?, data)
}

fn optional<'a>(item: &'a Value, key: &str) -> Result<Option<&'a Value>> {
    Ok(item.get(key)?.filter(|v| v.kind() != Kind::Null))
}

fn selected(s: Subject<'_>, key: &str, item: &Value, field: &str) -> Result<()> {
    let Some(part) = s.get(key) else {
        return Ok(());
    };
    let actual = item.required(field)?;
    if let Part::Bool(expected) = part {
        if actual.boolean()? != *expected {
            return Err(ContractError::Scope);
        }
        Ok(())
    } else {
        echo(actual, part)
    }
}
