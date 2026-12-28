//! Managed Kafka and NATS control-plane reviews. No native broker calls.
//!
//! Use `kafka::v1alpha1::api` and `mnq::v1beta1::nats` operations.
//! Only the two public Kafka catalog reads omit a product review. Supply
//! `Intent::sensitive` for protected responses and credential changes.
//! Returned endpoints are observations, never destinations for SDK credentials.

use super::*;
use crate::control::mnq::v1beta1::nats as n;
use crate::identity::{Region, ResourceId, ResourceName, Srn, Zone};
use crate::wire::{json::Kind, scalar::Timestamp};
use kafka::v1alpha1::api as k;

mod brokers;
mod capacity;
mod catalog;
mod files;
mod lifecycle;
mod nats;
mod networks;
mod review;

pub use capacity::{KafkaPlacement, KafkaPlan, NatsReservation, NatsStorage};
pub use lifecycle::KafkaState;
pub use review::{StreamAction, StreamReview};

enum Product {
    Kafka,
    Nats,
}

fn operation(spec: &Spec) -> Result<(Product, &'static str)> {
    let bad = ContractError::Route;
    match (spec.owner, spec.service.as_str(), spec.version) {
        (52, "kafka", ApiVersion::V1Alpha1) => {
            let op = spec.key.strip_prefix("kafka/v1alpha1/Api/").ok_or(bad)?;
            match op {
                "ListClusters"
                | "GetCluster"
                | "CreateCluster"
                | "UpdateCluster"
                | "DeleteCluster"
                | "GetClusterCertificateAuthority"
                | "RenewClusterCertificateAuthority"
                | "ListUsers"
                | "UpdateUser"
                | "CreateEndpoint"
                | "DeleteEndpoint"
                | "ListNodeTypes"
                | "ListVersions" => Ok((Product::Kafka, op)),
                _ => Err(bad),
            }
        }
        (52, "mnq", ApiVersion::V1Beta1) => {
            let op = spec.key.strip_prefix("mnq/v1beta1/NatsApi/").ok_or(bad)?;
            match op {
                "ListNatsAccounts"
                | "CreateNatsAccount"
                | "GetNatsAccount"
                | "UpdateNatsAccount"
                | "DeleteNatsAccount"
                | "ListNatsCredentials"
                | "GetNatsCredentials"
                | "CreateNatsCredentials"
                | "DeleteNatsCredentials" => Ok((Product::Nats, op)),
                _ => Err(bad),
            }
        }
        _ => Err(bad),
    }
}

fn region(s: Subject<'_>) -> Result<Region> {
    let Locality::Regional(region) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    Ok(region)
}

fn action<'a>(s: Subject<'a>, spec: &Spec, intent: Intent<'a>) -> Result<StreamAction<'a>> {
    let Approval::Streams(review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    review.check(s, spec)
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let (product, op) = operation(spec)?;
    region(s)?;
    if op == "ListNodeTypes" || op == "ListVersions" {
        if let Some(version) = text(s, "version")? {
            capacity::version(version)?;
        }
        return Ok(());
    }
    let choice = action(s, spec, intent)?;
    if !intent.sensitive {
        return Err(ContractError::Intent);
    }
    for field in s.fields {
        if matches!(field.part, Part::Null) {
            return Err(ContractError::Value);
        }
        if field.field.name.ends_with("_id") {
            id(field.part.text()?)?;
        }
    }
    if spec.method == Method::Patch && !s.fields.iter().any(|f| f.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    if matches!(
        op,
        "ListClusters" | "ListNatsAccounts" | "ListNatsCredentials"
    ) && s.query("project_id").is_none()
    {
        return Err(ContractError::Scope);
    }
    match product {
        Product::Kafka => brokers::request(s, op, choice),
        Product::Nats => nats::request(s, op, choice),
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let (product, op) = operation(spec)?;
    scope(s, data, false)?;
    if matches!(op, "ListNodeTypes" | "ListVersions") {
        return catalog::response(s, op, data);
    }
    let choice = action(s, spec, s.intent)?;
    match product {
        Product::Kafka => brokers::response(s, op, data, choice),
        Product::Nats => nats::response(s, op, data, choice),
    }
}

fn scope(s: Subject<'_>, v: &Value, required: bool) -> Result<()> {
    check_account(s.account(), v)?;
    if let Some(value) = v.get("region")? {
        equal(value, region(s)?.as_str())?;
    } else if required {
        return Err(ContractError::Missing);
    }
    for key in [
        "cluster_id",
        "nats_account_id",
        "nats_credentials_id",
        "endpoint_id",
    ] {
        if let (Some(expected), Some(value)) = (s.get(key), v.get(key)?) {
            echo(value, expected)?;
        }
    }
    let time = |key| -> Result<Option<Timestamp>> {
        optional(v, key)?
            .map(|t| Ok(t.with_text(Timestamp::parse)??))
            .transpose()
    };
    if let (Some(start), Some(end)) = (time("created_at")?, time("updated_at")?)
        && end < start
    {
        return Err(ContractError::Value);
    }
    for key in ["password", "secret_key", "secret", "token"] {
        if v.get(key)?.is_some() {
            return Err(ContractError::Value);
        }
    }
    Ok(())
}

fn text<'a>(s: Subject<'a>, key: &str) -> Result<Option<&'a str>> {
    s.get(key).map(Part::text).transpose()
}

fn required<'a>(s: Subject<'a>, key: &str) -> Result<&'a str> {
    text(s, key)?.ok_or(ContractError::Missing)
}

fn bind(s: Subject<'_>, key: &str, expected: &str) -> Result<()> {
    if text(s, key)? != Some(expected) {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn object<'a>(s: Subject<'a>, part: &Part<'a>) -> Result<Subject<'a>> {
    let Part::Object(fields) = part else {
        return Err(ContractError::Value);
    };
    Ok(Subject { fields, ..s })
}

fn id(value: &str) -> Result<()> {
    ResourceId::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn label(value: &str, max: usize) -> Result<()> {
    if value.len() > max {
        return Err(ContractError::Limit);
    }
    if value.trim().is_empty() || value.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn optional<'a>(v: &'a Value, key: &str) -> Result<Option<&'a Value>> {
    Ok(v.get(key)?.filter(|x| x.kind() != Kind::Null))
}

fn unique(items: &[Value], i: usize, item: &Value, key: &str) -> Result<()> {
    item.required(key)?.with_text(|v| {
        for other in items.iter().take(i) {
            if equal(other.required(key)?, v).is_ok() {
                return Err(ContractError::Duplicate);
            }
        }
        Ok(())
    })?
}

fn page(data: &Value, name: &str, key: &str, check: impl Fn(&Value) -> Result<()>) -> Result<()> {
    let list = data.required(name)?.array()?;
    if list.len() > 100 {
        return Err(ContractError::Limit);
    }
    for (i, item) in list.iter().enumerate() {
        check(item)?;
        unique(list, i, item, key)?;
    }
    Ok(())
}

fn kafka_identity(
    s: Subject<'_>,
    v: &Value,
    kind: &str,
    field: &str,
    cluster: Option<&str>,
) -> Result<()> {
    scope(s, v, true)?;
    let actual = v.required(field)?;
    if field == "id" {
        actual.with_text(id)??;
    }
    if let Some(value) = v.get("srn")? {
        value.with_text(|name| {
            let srn = Srn::parse(name).map_err(|_| ContractError::Value)?;
            srn.verify_scope(
                s.destination.service(),
                s.destination.locality(),
                cluster.map(|id| ("clusters", id)),
                kind,
            )
            .map_err(|_| ContractError::Scope)?;
            equal(actual, srn.resource_id())
        })??;
    }
    Ok(())
}
