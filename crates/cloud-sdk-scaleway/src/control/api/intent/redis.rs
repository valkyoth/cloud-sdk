//! Redis v1 management only. No data protocol or connections to returned addresses.
use super::*;
use crate::control::redis::v1::api as model;
use crate::identity::{ResourceName, Srn, Zone};
use crate::wire::{
    json::Kind as Json,
    scalar::{self, Timestamp},
};
use core::net::Ipv4Addr;
use model::{Cluster, GetCluster};

mod access;
mod catalog;
mod clusters;
mod endpoints;
mod observe;
mod review;
mod settings;
use RedisEffect as Effect;
pub use review::{RedisEffect, RedisReview};

fn action(spec: &Spec) -> Result<&'static str> {
    if spec.owner != 48 || spec.service.as_str() != "redis" || spec.version != ApiVersion::V1 {
        return Err(ContractError::Route);
    }
    spec.key
        .strip_prefix("redis/v1/Api/")
        .ok_or(ContractError::Route)
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let op = action(spec)?;
    zone(s)?;
    for item in s.fields {
        // None of these nullable wrappers defines a null reset operation.
        if matches!(item.part, Part::Null) {
            return Err(ContractError::Value);
        }
        match item.field.name {
            "setting_name" | "node_type" => token(item.part.text()?)?,
            "name" | "user_name" | "metric_name" | "version" => label(item.part.text()?)?,
            "tags" => tags(array(&item.part)?)?,
            _ => {}
        }
    }
    if spec.method == Method::Patch && !s.fields.iter().any(|f| f.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    match op {
        "ListClusterVersions" | "ListNodeTypes" => return Ok(()),
        "ListClusters"
        | "GetCluster"
        | "GetEndpoint"
        | "GetAclRule"
        | "GetClusterMetrics"
        | "GetClusterCertificate"
        | "CreateCluster"
        | "UpdateCluster"
        | "MigrateCluster"
        | "DeleteCluster"
        | "RenewClusterCertificate"
        | "AddAclRules"
        | "SetAclRules"
        | "DeleteAclRule"
        | "AddEndpoints"
        | "SetEndpoints"
        | "UpdateEndpoint"
        | "DeleteEndpoint"
        | "AddClusterSettings"
        | "SetClusterSettings"
        | "DeleteClusterSetting" => {}
        _ => return Err(ContractError::Route),
    }
    // Cluster replies can contain usernames, addressing, ACLs and settings,
    // including under operations not marked sensitive by the generic risk table.
    if !intent.sensitive {
        return Err(ContractError::Intent);
    }
    if op == "ListClusters" {
        return clusters::scope(s);
    }
    let project = s.account().project().ok_or(ContractError::Scope)?;
    if op == "GetCluster" {
        return Ok(());
    }
    let evidence = review::checked(intent, spec)?;
    if op == "CreateCluster" {
        if evidence.target != Some((project, zone(s)?)) {
            return Err(ContractError::Scope);
        }
        return clusters::create(s, evidence);
    }
    let current = evidence.current()?;
    same(
        current.get(Cluster::PROJECT_ID)?.required()?,
        project.as_str(),
    )?;
    same(current.get(Cluster::ZONE)?.required()?, zone(s)?.as_str())?;
    if let Some(id) = s.path("cluster_id") {
        same(current.get(Cluster::ID)?.required()?, id.text()?)?;
    }
    if spec.method != Method::Get
        && !current
            .get(Cluster::STATUS)?
            .required()?
            .inspect(|state| state == "ready" || op == "DeleteCluster" && state == "error")?
    {
        return Err(ContractError::Intent);
    }
    match op {
        "GetClusterMetrics" => observe::window(s).map(|_| ()),
        "GetClusterCertificate" | "RenewClusterCertificate" => {
            if !current.get(Cluster::TLS_ENABLED)?.required()? {
                return Err(ContractError::Combination);
            }
            if op == "RenewClusterCertificate" {
                evidence.require(Effect::RotateCertificate)?;
            }
            Ok(())
        }
        "GetAclRule" | "AddAclRules" | "SetAclRules" | "DeleteAclRule" => {
            access::request(s, op, evidence, &current)
        }
        "GetEndpoint" | "AddEndpoints" | "SetEndpoints" | "UpdateEndpoint" | "DeleteEndpoint" => {
            endpoints::request(s, op, evidence, &current)
        }
        "AddClusterSettings" | "SetClusterSettings" | "DeleteClusterSetting" => {
            settings::request(s, op, evidence, &current)
        }
        "UpdateCluster" => clusters::patch(s, evidence),
        "MigrateCluster" => catalog::migrate(s, evidence, &current),
        "DeleteCluster" => evidence.require(Effect::DataLoss),
        _ => Err(ContractError::Route),
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let op = action(spec)?;
    match op {
        "ListClusterVersions" | "ListNodeTypes" => catalog::response(s, op, data),
        "GetCluster" | "ListClusters" => clusters::read(s, op, data),
        "GetClusterCertificate" => observe::certificate(data, review::checked(s.intent, spec)?),
        "GetClusterMetrics" => observe::metrics(s, data),
        "GetAclRule" | "AddAclRules" | "SetAclRules" => {
            access::response(s, op, data, review::checked(s.intent, spec)?)
        }
        "GetEndpoint" | "AddEndpoints" | "SetEndpoints" | "UpdateEndpoint" => {
            endpoints::response(s, op, data, review::checked(s.intent, spec)?)
        }
        "AddClusterSettings" | "SetClusterSettings" => {
            settings::response(s, op, data, review::checked(s.intent, spec)?)
        }
        "CreateCluster"
        | "DeleteCluster"
        | "MigrateCluster"
        | "UpdateCluster"
        | "RenewClusterCertificate"
        | "DeleteAclRule"
        | "DeleteEndpoint"
        | "DeleteClusterSetting" => {
            clusters::changed(s, op, data, review::checked(s.intent, spec)?)
        }
        _ => Err(ContractError::Route),
    }
}

fn zone(s: Subject<'_>) -> Result<Zone> {
    match s.destination.locality() {
        Locality::Zonal(z) => Ok(z),
        _ => Err(ContractError::Route),
    }
}

fn label(value: &str) -> Result<()> {
    if value.trim().is_empty() || value.contains(char::is_control) || value.len() > 1024 {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn token(value: &str) -> Result<()> {
    ResourceName::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn text<'a>(s: Subject<'a>, field: &str) -> Result<&'a str> {
    s.get(field).ok_or(ContractError::Missing)?.text()
}

fn object<'a>(part: &'a Part<'a>) -> Result<&'a [Assigned<'a>]> {
    match part {
        Part::Object(items) if !items.iter().any(|f| matches!(f.part, Part::Null)) => Ok(items),
        _ => Err(ContractError::Value),
    }
}

fn field<'a>(items: &'a [Assigned<'a>], key: &str) -> Option<&'a Part<'a>> {
    input::find(items, Location::Body, key)
}

fn required<'a>(items: &'a [Assigned<'a>], key: &str) -> Result<&'a str> {
    field(items, key).ok_or(ContractError::Missing)?.text()
}

fn array<'a>(part: &'a Part<'a>) -> Result<&'a [Part<'a>]> {
    match part {
        Part::Array(items) => Ok(items),
        _ => Err(ContractError::Value),
    }
}

fn same(v: Observed<'_>, expected: &str) -> Result<()> {
    v.inspect(|value| value == expected)?
        .then_some(())
        .ok_or(ContractError::Scope)
}

fn unchanged(v: Observed<'_>, expected: &Value) -> Result<()> {
    v.inspect(|value| equal(expected, value))?
}

fn optional<'a>(v: &'a Value, key: &str) -> Result<Option<&'a Value>> {
    Ok(v.get(key)?.filter(|x| x.kind() != Json::Null))
}

fn timestamp(v: &Value, key: &str) -> Result<Option<Timestamp>> {
    optional(v, key)?
        .map(|t| Ok(t.with_text(Timestamp::parse)??))
        .transpose()
}

fn tags(items: &[Part<'_>]) -> Result<()> {
    if items.len() > 128 {
        return Err(ContractError::Limit);
    }
    for (i, tag) in items.iter().enumerate() {
        let value = tag.text()?;
        label(value)?;
        if items.iter().take(i).any(|p| p.text() == Ok(value)) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn unique(items: &[Value], key: Option<&str>, limit: usize) -> Result<()> {
    if items.len() > limit {
        return Err(ContractError::Limit);
    }
    fn member<'a>(item: &'a Value, key: Option<&str>) -> Result<&'a Value> {
        match key {
            Some(k) => Ok(item.required(k)?),
            None => Ok(item),
        }
    }
    for (i, item) in items.iter().enumerate() {
        member(item, key)?.with_text(|v| {
            label(v)?;
            for other in items.iter().take(i) {
                if member(other, key)?.with_text(|x| x == v)? {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        })??;
    }
    Ok(())
}
