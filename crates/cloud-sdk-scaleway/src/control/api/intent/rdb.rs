//! Regional Managed PostgreSQL/MySQL contracts. No SQL or download client.
use super::*;
use crate::identity::{Region, ResourceId, Zone};
use crate::wire::{json::Kind as Json, scalar::Timestamp};

mod access;
mod catalog;
mod changes;
mod diagnostics;
mod handoff;
mod lifecycle;
mod network;
mod readiness;
mod recovery;
mod resources;
mod results;
mod review;

use changes::Fields;
pub use review::{RdbChange, RdbEvidence, RdbReview};

fn operation(spec: &Spec) -> Result<&str> {
    if spec.service.as_str() != "rdb" || spec.version != ApiVersion::V1 || spec.experimental {
        return Err(ContractError::Route);
    }
    spec.key
        .strip_prefix("rdb/v1/Api/")
        .ok_or(ContractError::Route)
}

fn region(s: Subject<'_>) -> Result<Region> {
    match s.destination.locality() {
        Locality::Regional(region) => Ok(region),
        _ => Err(ContractError::Route),
    }
}

fn read(spec: &Spec, name: &str) -> Result<Option<&'static str>> {
    let (list, sensitive) = match name {
        "GetEndpoint" | "GetInstance" | "GetReadReplica" | "GetSnapshot" => (None, false),
        "GetDatabaseBackup"
        | "GetInstanceCertificate"
        | "GetInstanceLog"
        | "GetInstanceMetrics" => (None, true),
        "ListDatabaseBackups" => (Some("database_backups"), true),
        "ListDatabaseEngines" => (Some("engines"), false),
        "ListDatabases" => (Some("databases"), true),
        "ListInstanceACLRules" => (Some("rules"), true),
        "ListInstanceLogs" => (Some("instance_logs"), true),
        "ListInstanceLogsDetails" => (Some("details"), true),
        "ListInstances" => (Some("instances"), false),
        "ListNodeTypes" => (Some("node_types"), false),
        "ListPrivileges" => (Some("privileges"), true),
        "ListSnapshots" => (Some("snapshots"), false),
        "ListUsers" => (Some("users"), true),
        _ => return Err(ContractError::Route),
    };
    let paged = list.filter(|key| !matches!(*key, "instance_logs" | "details"));
    if spec.owner != 46
        || spec.method != Method::Get
        || spec.risk != Risk::Read
        || spec.precondition
        || spec.sensitive_read != sensitive
        || spec.pages.map(|p| p.name) != paged
        || spec.body != schema::Body::None
        || !matches!(spec.reply, schema::Reply::Json200)
    {
        return Err(ContractError::Route);
    }
    Ok(list)
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let name = operation(spec)?;
    if s.destination.service() != spec.service
        || !spec.locations.admits(Locality::Regional(region(s)?))
    {
        return Err(ContractError::Route);
    }
    if !matches!(name, "ListDatabaseEngines" | "ListNodeTypes")
        && s.account() == AccountScope::Unscoped
    {
        return Err(ContractError::Scope);
    }
    for field in s.fields {
        if field.field.location == Location::Path {
            let value = field.part.text()?;
            if field.field.name == "name" {
                label(value)?;
            } else {
                uuid(value)?;
            }
        }
    }
    if spec.owner == 47 {
        return changes::request(s, spec, intent, name);
    }
    read(spec, name)?;
    if matches!(
        name,
        "ListInstances" | "ListSnapshots" | "ListDatabaseBackups"
    ) {
        let field = if s.account().project().is_some() {
            "project_id"
        } else {
            "organization_id"
        };
        if s.query(field).is_none() {
            return Err(ContractError::Scope);
        }
    }
    if let Some(id) = s.query("instance_id") {
        uuid(id.text()?)?;
    }
    for key in [
        "name",
        "owner",
        "version",
        "database_name",
        "user_name",
        "metric_name",
    ] {
        if let Some(value) = s.query(key) {
            label(value.text()?)?;
        }
    }
    if let Some(Part::Array(tags)) = s.query("tags") {
        unique_text(tags, label)?;
    }
    if name == "GetInstanceMetrics" {
        window(s)?;
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let name = operation(spec)?;
    reject_secrets(data)?;
    if spec.owner == 47 {
        return results::check(s, spec, name, data);
    }
    let Some(list) = read(spec, name)? else {
        return match name {
            "GetInstance" => resources::instance(s, data),
            "GetEndpoint" => resources::endpoint(s, data),
            "GetReadReplica" => resources::replica(s, data),
            "GetSnapshot" => diagnostics::snapshot(s, data),
            "GetDatabaseBackup" => diagnostics::backup(s, data),
            "GetInstanceCertificate" => diagnostics::certificate(data),
            "GetInstanceLog" => diagnostics::log(s, data),
            "GetInstanceMetrics" => diagnostics::metrics(s, data),
            _ => Err(ContractError::Route),
        };
    };
    let items = data.required(list)?.array()?;
    // Log metadata has no page parameter or total. Keep it bounded separately.
    limit(items.len(), if spec.pages.is_some() { 100 } else { 1024 })?;
    for (i, item) in items.iter().enumerate() {
        let key = match list {
            "instances" => {
                resources::instance(s, item)?;
                "id"
            }
            "snapshots" => {
                diagnostics::snapshot(s, item)?;
                "id"
            }
            "database_backups" => {
                diagnostics::backup(s, item)?;
                "id"
            }
            "instance_logs" => {
                diagnostics::log(s, item)?;
                "id"
            }
            "details" => {
                diagnostics::detail(item)?;
                "log_name"
            }
            "engines" => {
                catalog::engine(s, item)?;
                "name"
            }
            "node_types" => {
                catalog::node(s, item)?;
                "name"
            }
            "databases" => {
                catalog::database(s, item)?;
                "name"
            }
            "users" => {
                catalog::user(item)?;
                "name"
            }
            "rules" => {
                catalog::acl(item)?;
                "ip"
            }
            "privileges" => {
                catalog::privilege(s, item)?;
                unique(prior(items, i)?, item, &["database_name", "user_name"])?;
                continue;
            }
            _ => return Err(ContractError::Route),
        };
        unique(prior(items, i)?, item, &[key])?;
        if let Some(filter) = s.query("name") {
            let needle = filter.text()?;
            if !item.required("name")?.with_text(|v| v.contains(needle))? {
                return Err(ContractError::Scope);
            }
        }
    }
    Ok(())
}

fn limit(actual: usize, maximum: usize) -> Result<()> {
    if actual > maximum {
        Err(ContractError::Limit)
    } else {
        Ok(())
    }
}

fn label(text: &str) -> Result<()> {
    limit(text.len(), 255)?;
    if text.trim().is_empty() || text.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn uuid(text: &str) -> Result<()> {
    ResourceId::new(text)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn checked(value: &Value, check: fn(&str) -> Result<()>) -> Result<()> {
    value.with_text(check)?
}

fn present<'a>(item: &'a Value, key: &str) -> Result<Option<&'a Value>> {
    Ok(item.get(key)?.filter(|v| v.kind() != Json::Null))
}

fn same(a: &Value, b: &Value) -> Result<()> {
    a.with_text(|text| equal(b, text))?
}

fn prior<T>(items: &[T], index: usize) -> Result<&[T]> {
    items.get(..index).ok_or(ContractError::Limit)
}

fn unique(items: &[Value], current: &Value, keys: &[&str]) -> Result<()> {
    for old in items {
        let mut matched = true;
        for key in keys {
            if same(old.required(key)?, current.required(key)?).is_err() {
                matched = false;
                break;
            }
        }
        if matched {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn unique_text(items: &[Part<'_>], check: fn(&str) -> Result<()>) -> Result<()> {
    limit(items.len(), 256)?;
    for (i, item) in items.iter().enumerate() {
        let text = item.text()?;
        check(text)?;
        if prior(items, i)?.iter().any(|old| old.text() == Ok(text)) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn window(s: Subject<'_>) -> Result<(Option<Timestamp>, Option<Timestamp>)> {
    let date = |field| {
        s.get(field)
            .filter(|v| !matches!(v, Part::Null))
            .map(|part| Ok::<_, ContractError>(Timestamp::parse(part.text()?)?))
            .transpose()
    };
    let (from, to) = (date("start_date")?, date("end_date")?);
    if matches!((from,to), (Some(a), Some(b)) if a >= b) {
        return Err(ContractError::Combination);
    }
    Ok((from, to))
}

// Request credentials and embedded key material never belong in RDB replies,
// including unknown extensions. Recursion is bounded by the JSON decoder.
fn reject_secrets(value: &Value) -> core::result::Result<(), crate::wire::CodecError> {
    use crate::wire::CodecError;
    match value.kind() {
        Json::Array => value.array()?.iter().try_for_each(reject_secrets),
        Json::Object => value.visit_fields(|name, child| {
            if [
                "password",
                "private_key",
                "privateKey",
                "secret_key",
                "access_token",
            ]
            .iter()
            .any(|key| name.eq_ignore_ascii_case(key))
            {
                return Err(CodecError::InvalidJson);
            }
            reject_secrets(child)
        }),
        Json::Text if value.with_text(|s| s.contains("PRIVATE KEY-----"))? => {
            Err(CodecError::InvalidJson)
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::rdb::v1::api::{
        DeleteInstanceACLRules, GetInstance, RestoreDatabaseBackup,
    };
    use schema::Source;

    #[test]
    fn new_namespace_and_operation_or_relaxed_risk_require_a_fresh_review() {
        let mut read_spec = GetInstance::SPEC;
        assert_eq!(read(&read_spec, "GetFuture"), Err(ContractError::Route));
        read_spec.key = "rdb/v1/EncryptionApi/GetEncryptionKey";
        assert_eq!(operation(&read_spec), Err(ContractError::Route));
        let mut restore = RestoreDatabaseBackup::SPEC;
        assert_eq!(
            changes::route(&restore, "RestoreFuture"),
            Err(ContractError::Route)
        );
        restore.risk = Risk::BillableMutation;
        assert_eq!(
            changes::route(&restore, "RestoreDatabaseBackup"),
            Err(ContractError::Route)
        );
        let mut delete = DeleteInstanceACLRules::SPEC;
        delete.body = schema::Body::None;
        assert_eq!(
            changes::route(&delete, "DeleteInstanceACLRules"),
            Err(ContractError::Route)
        );
    }
}
