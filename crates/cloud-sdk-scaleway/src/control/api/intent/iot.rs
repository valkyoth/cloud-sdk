//! Control-plane IoT Hub v1: no broker session, delivery or remote execution.
use super::*;
use crate::control::iot::v1::api as m;
use crate::identity::{BucketName, Region, ResourceId, ResourceName, Srn};
use crate::wire::{json::Kind, scalar::Timestamp};
use review::*;

mod credentials;
mod devices;
mod filters;
mod hubs;
mod metrics;
mod networks;
pub mod review;
mod routes;
mod twins;

enum Domain {
    Hubs,
    Devices,
    Metrics,
    Networks,
    Routes,
    Twins,
}

fn operation(spec: &Spec) -> Result<(Domain, &'static str)> {
    if spec.owner != 58 || spec.service.as_str() != "iot" || spec.version != ApiVersion::V1 {
        return Err(ContractError::Route);
    }
    let op = spec
        .key
        .strip_prefix("iot/v1/Api/")
        .ok_or(ContractError::Route)?;
    let domain = match op {
        "ListHubs" | "CreateHub" | "GetHub" | "UpdateHub" | "DeleteHub" | "EnableHub"
        | "DisableHub" | "GetHubCA" | "SetHubCA" => Domain::Hubs,
        "ListDevices"
        | "CreateDevice"
        | "GetDevice"
        | "UpdateDevice"
        | "DeleteDevice"
        | "EnableDevice"
        | "DisableDevice"
        | "GetDeviceCertificate"
        | "SetDeviceCertificate"
        | "RenewDeviceCertificate" => Domain::Devices,
        "GetHubMetrics" | "GetDeviceMetrics" => Domain::Metrics,
        "ListNetworks" | "CreateNetwork" | "GetNetwork" | "DeleteNetwork" => Domain::Networks,
        "ListRoutes" | "CreateRoute" | "GetRoute" | "UpdateRoute" | "DeleteRoute" => Domain::Routes,
        "ListTwinDocuments"
        | "GetTwinDocument"
        | "PutTwinDocument"
        | "PatchTwinDocument"
        | "DeleteTwinDocument"
        | "DeleteTwinDocuments" => Domain::Twins,
        _ => return Err(ContractError::Route),
    };
    Ok((domain, op))
}

fn checked<'a>(s: Subject<'a>, op: &str, spec: &Spec) -> Result<Review<'a>> {
    let Approval::Iot(review) = s.intent.approval else {
        return Err(ContractError::Intent);
    };
    if review.operation != spec.key || !s.intent.sensitive {
        return Err(ContractError::Intent);
    }
    if review.account != Some(s.account())
        || s.account().project().is_none()
        || review.region != Some(Region::FrPar)
        || s.destination.locality() != Locality::Regional(Region::FrPar)
        || review.hub.is_none() != matches!(op, "CreateHub" | "ListHubs")
    {
        return Err(ContractError::Scope);
    }
    Ok(*review)
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, _: Intent<'_>) -> Result<()> {
    let (domain, op) = operation(spec)?;
    let r = checked(s, op, spec)?;
    if spec.method == Method::Patch && !s.fields.iter().any(|f| f.field.location == Location::Body)
    {
        return Err(ContractError::Missing);
    }
    for pair in s.fields {
        let key = pair.field.name;
        if matches!(pair.part, Part::Null) && !(op == "UpdateDevice" && key == "description") {
            return Err(ContractError::Value);
        }
        if matches!(key, "device_id" | "route_id" | "hub_id" | "network_id") {
            uuid(pair.part.text()?)?;
        }
        if key == "name" {
            label(pair.part.text()?, 255)?;
        }
    }
    if op != "UpdateDevice"
        && (s.get("hub_id").is_some()
            || matches!(op, "ListDevices" | "ListRoutes" | "ListNetworks"))
    {
        bind(s, "hub_id", r.parent()?)?;
    }
    let credentials = match domain {
        Domain::Hubs => hubs::request(s, op, r)?,
        Domain::Devices => devices::request(s, op, r)?,
        Domain::Metrics => metrics::request(s, op, r)?,
        Domain::Networks => networks::request(s, op, r)?,
        Domain::Routes => routes::request(s, op, r)?,
        Domain::Twins => twins::request(s, op, r)?,
    };
    if credentials != r.credentials {
        return Err(ContractError::Intent);
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let (domain, op) = operation(spec)?;
    let r = checked(s, op, spec)?;
    scope(s, data)?;
    if op != "CreateNetwork" && data.get("secret")?.is_some()
        || !matches!(op, "CreateDevice" | "RenewDeviceCertificate")
            && data.get("certificate")?.is_some()
        || !matches!(op, "GetDeviceCertificate" | "SetDeviceCertificate")
            && data.get("certificate_pem")?.is_some()
        || op != "GetHubCA" && data.get("ca_cert_pem")?.is_some()
    {
        return Err(ContractError::Value);
    }
    match domain {
        Domain::Hubs => hubs::response(s, op, data, r),
        Domain::Devices => devices::response(s, op, data, r),
        Domain::Metrics => metrics::response(s, data, r),
        Domain::Networks => networks::response(s, op, data, r),
        Domain::Routes => routes::response(s, op, data, r),
        Domain::Twins => twins::response(s, op, data),
    }
}

fn uuid(v: &str) -> Result<()> {
    ResourceId::new(v)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn bound(size: usize, limit: usize) -> Result<()> {
    if size > limit {
        return Err(ContractError::Limit);
    }
    Ok(())
}

fn label(v: &str, max: usize) -> Result<()> {
    bound(v.len(), max)?;
    if v.trim().is_empty() || v.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn text<'a>(s: Subject<'a>, key: &str) -> Result<Option<&'a str>> {
    s.get(key).map(Part::text).transpose()
}

fn required<'a>(s: Subject<'a>, key: &str) -> Result<&'a str> {
    text(s, key)?.ok_or(ContractError::Missing)
}

fn flag(s: Subject<'_>, key: &str) -> Result<Option<bool>> {
    match s.get(key) {
        Some(Part::Bool(b)) => Ok(Some(*b)),
        None => Ok(None),
        _ => Err(ContractError::Value),
    }
}

fn object<'a>(s: Subject<'a>, key: &str) -> Result<Subject<'a>> {
    let Some(Part::Object(fields)) = s.get(key) else {
        return Err(ContractError::Missing);
    };
    if fields.is_empty() || fields.iter().any(|f| matches!(f.part, Part::Null)) {
        return Err(ContractError::Value);
    }
    Ok(Subject { fields, ..s })
}

fn bind(s: Subject<'_>, key: &str, wanted: &str) -> Result<()> {
    same(text(s, key)? == Some(wanted))
}

fn same(condition: bool) -> Result<()> {
    if !condition {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn observed(item: Presence<Observed<'_>>, wanted: &str) -> Result<()> {
    same(item.required()?.inspect(|v| v == wanted)?)
}

fn optional<'a>(v: &'a Value, key: &str) -> Result<Option<&'a Value>> {
    Ok(v.get(key)?.filter(|v| v.kind() != Kind::Null))
}

fn scope(s: Subject<'_>, item: &Value) -> Result<()> {
    check_account(s.account(), item)?;
    // Some envelopes omit parent identifiers. If provided, they must
    // agree with the reviewed parent (or the approved move destination).
    if let Some(hub) = item.get("hub_id")? {
        let Approval::Iot(review) = s.intent.approval else {
            return Err(ContractError::Intent);
        };
        if let Some(expected) = text(s, "hub_id")?.or(review.hub.map(ResourceId::as_str)) {
            equal(hub, expected)?;
        }
    }
    for key in [
        "device_id",
        "network_id",
        "route_id",
        "twin_id",
        "document_name",
    ] {
        if let (Some(expected), Some(value)) = (s.path(key), item.get(key)?) {
            echo(value, expected)?;
        }
    }
    if let Some(region) = item.get("region")? {
        equal(region, Region::FrPar.as_str())?;
    }
    for key in [
        "key",
        "private_key",
        "secret_key",
        "password",
        "token",
        "credentials",
        "private_key_pem",
    ] {
        if item.get(key)?.is_some() {
            return Err(ContractError::Value);
        }
    }
    let time = |key| -> Result<Option<Timestamp>> {
        optional(item, key)?
            .map(|t| Ok(t.with_text(Timestamp::parse)??))
            .transpose()
    };
    if let (Some(a), Some(b)) = (time("created_at")?, time("updated_at")?)
        && a > b
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn resource(
    s: Subject<'_>,
    item: &Value,
    kind: &str,
    path: &str,
    parent: Option<&str>,
) -> Result<()> {
    scope(s, item)?;
    for key in ["secret", "certificate", "certificate_pem", "ca_cert_pem"] {
        if item.get(key)?.is_some() {
            return Err(ContractError::Value);
        }
    }
    let id = item.required("id")?;
    id.with_text(uuid)??;
    if let Some(expected) = s.path(path) {
        echo(id, expected)?;
    }
    if let Some(expected) = parent {
        equal(item.required("hub_id")?, expected)?;
        same(!id.with_text(|v| v == expected)?)?;
    }
    let name = item.required("name")?;
    name.with_text(|v| label(v, 255))??;
    if let Some(expected) = s.get("name") {
        echo(name, expected)?;
    }
    if let Some(value) = item.get("srn")? {
        value.with_text(|v| {
            let srn = Srn::parse(v).map_err(|_| ContractError::Value)?;
            srn.verify_scope(
                s.destination.service(),
                s.destination.locality(),
                None,
                kind,
            )
            .map_err(|_| ContractError::Scope)?;
            equal(id, srn.resource_id())
        })??;
    }
    Ok(())
}

fn page(
    data: &Value,
    field: &str,
    key: &str,
    max: usize,
    check: impl Fn(&Value) -> Result<()>,
) -> Result<()> {
    let list = data.required(field)?.array()?;
    bound(list.len(), max)?;
    for (i, item) in list.iter().enumerate() {
        check(item)?;
        item.required(key)?.with_text(|v| {
            for earlier in list.iter().take(i) {
                if equal(earlier.required(key)?, v).is_ok() {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        })??;
    }
    Ok(())
}
