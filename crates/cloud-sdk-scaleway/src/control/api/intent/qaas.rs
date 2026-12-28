//! QaaS control contracts. Opaque workload bytes are never interpreted.
use super::*;
use crate::identity::ResourceId;
use crate::wire::{
    json::Kind as Json,
    scalar::{Duration, Timestamp},
};

mod admission;
mod catalog;
mod lifecycle;
mod observation;
mod replies;
mod requests;
mod review;
mod timing;

pub use review::{QaasChange, QaasDimensions, QaasEvidence, QaasReview};
pub use timing::QaasBooking;

const PAYLOAD: usize = 256 * 1024;
const OPTIONS: usize = 64 * 1024;
const CONTENT: [&str; 2] = ["perceval_circuit", "qiskit_circuit"];

pub(super) fn request(s: Subject<'_>, spec: &Spec, _: Intent<'_>) -> Result<()> {
    let op = admission::operation(s, spec)?;
    requests::check(s, spec, op)
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, v: &Value) -> Result<()> {
    let op = admission::operation(s, spec)?;
    replies::check(s, spec, op, v)
}

fn consent(yes: bool) -> Result<()> {
    if !yes {
        return Err(ContractError::Intent);
    }
    Ok(())
}

fn bound(actual: usize, max: usize) -> Result<()> {
    if actual > max {
        return Err(ContractError::Limit);
    }
    Ok(())
}

fn text(value: &str, max: usize) -> Result<()> {
    bound(value.len(), max)?;
    if value.trim().is_empty() || value.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn label(value: &str) -> Result<()> {
    text(value, 255)
}

fn uuid(value: &str) -> Result<()> {
    ResourceId::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

// Only bound the transport representation. No parsing of the inner language,
// decompression, workload validation or interpretation of returned data.
fn opaque(value: &str, max: usize) -> Result<()> {
    bound(value.len(), max)?;
    if value.is_empty() {
        return Err(ContractError::Missing);
    }
    Ok(())
}

fn previous<T>(items: &[T], i: usize) -> Result<&[T]> {
    items.get(..i).ok_or(ContractError::Limit)
}

fn body<'a>(s: Subject<'a>, key: &str) -> Option<&'a Part<'a>> {
    input::find(s.fields, Location::Body, key)
}

fn required<'a>(s: Subject<'a>, key: &str) -> Result<&'a str> {
    s.get(key).ok_or(ContractError::Missing)?.text()
}

fn array<'a>(part: &'a Part<'a>) -> Result<&'a [Part<'a>]> {
    if let Part::Array(list) = part {
        Ok(list)
    } else {
        Err(ContractError::Value)
    }
}

#[derive(Clone, Copy)]
struct Object<'a>(&'a [Assigned<'a>]);

impl<'a> Object<'a> {
    fn new(part: &'a Part<'a>) -> Result<Self> {
        if let Part::Object(fields) = part {
            Ok(Self(fields))
        } else {
            Err(ContractError::Value)
        }
    }

    fn get(self, key: &str) -> Option<&'a Part<'a>> {
        input::find(self.0, Location::Body, key)
    }

    fn text(self, key: &str) -> Result<&'a str> {
        self.get(key).ok_or(ContractError::Missing)?.text()
    }
}

fn present<'a>(item: &'a Value, name: &str) -> Result<Option<&'a Value>> {
    Ok(item.get(name)?.filter(|x| x.kind() != Json::Null))
}

fn checked(value: &Value, check: fn(&str) -> Result<()>) -> Result<()> {
    value.with_text(check)?
}

fn same(a: &Value, b: &Value) -> Result<bool> {
    Ok(a.with_text(|name| b.with_text(|other| name == other))??)
}

fn unique(items: &[Value], value: &Value, field: Option<&str>) -> Result<()> {
    for old in items {
        let earlier = if let Some(key) = field {
            old.required(key)?
        } else {
            old
        };
        if same(earlier, value)? {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn ownership(s: Subject<'_>, item: &Value) -> Result<()> {
    check_account(s.account(), item)?;
    equal(
        item.required("project_id")?,
        s.account().project().ok_or(ContractError::Scope)?.as_str(),
    )
}

fn selected(s: Subject<'_>, v: &Value, key: &str) -> Result<()> {
    if let Some(expected) = s.get(key) {
        echo(v.required(key)?, expected)?
    }
    Ok(())
}

fn identifier(s: Subject<'_>, v: &Value, kind: &str, key: &str) -> Result<()> {
    let id = v.required("id")?;
    checked(id, uuid)?;
    if let Some(expected) = s.path(key) {
        echo(id, expected)?
    }
    if let Some(alias) = v.get(key)?
        && !same(id, alias)?
    {
        return Err(ContractError::Scope);
    }
    if let Some(value) = v.get("srn")? {
        value.with_text(|text| {
            let srn = crate::identity::Srn::parse(text).map_err(|_| ContractError::Value)?;
            if srn.product() != "quantum"
                || srn.resource_type() != kind
                || srn.parent().is_some()
                || srn.locality() != Locality::Global
            {
                return Err(ContractError::Scope);
            }
            equal(id, srn.resource_id())
        })??;
    }
    Ok(())
}

fn url(value: &str) -> Result<()> {
    // Syntax only. No target is selected from a returned URL.
    bound(value.len(), 4096)?;
    crate::endpoint::ReturnedUrl::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn scoped(actual: &str, expected: ResourceId<'_>) -> Result<()> {
    if actual != expected.as_str() {
        return Err(ContractError::Scope);
    }
    Ok(())
}
