//! Additional review for Elastic Metal control operations.
//!
//! Use the generated operations and an independently verified `MetalReview`.
//! Review evidence neither grants remote access nor replaces the separate
//! execution decision. Keep sensitive response data in scoped callbacks.
//!
//! ```
//! use cloud_sdk_scaleway::control::{Intent, baremetal::v1::api::GetServer, metal::MetalReview};
//! use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Zone};
//!
//! let account = AccountScope::Project(ProjectId::new("11111111-1111-4111-8111-111111111111")?);
//! let selected = ["33333333-3333-4333-8333-333333333333"];
//! let review = MetalReview::for_operation::<GetServer>(account, Zone::FrPar1, &selected);
//! let request = GetServer::request(selected[0])?;
//! let intent = Intent::default().metal(&review).sensitive();
//! # let _ = (request, intent);
//! # Ok::<(), Box<dyn core::error::Error>>(())
//! ```

use super::*;
use crate::identity::{ResourceId, Srn, Zone};
use crate::wire::{json::Kind as Json, scalar::Timestamp};
use baremetal::v1::api as bm;

mod credentials;
mod install;
mod layout;
mod network;
mod observe;
mod request;
mod response;
mod review;

pub use network::*;
pub use observe::MetalGoal;
pub use review::*;

fn action(spec: &Spec) -> Result<&str> {
    if spec.owner == 38 {
        return network::action(spec);
    }
    if spec.owner != 37 || spec.service.as_str() != "baremetal" || spec.version != ApiVersion::V1 {
        return Err(ContractError::Route);
    }
    // An empty collection has no rows on which to enforce the operation match.
    if spec.pages.is_some()
        && !matches!(
            spec.key,
            bm::ListOffers::ID
                | bm::ListOptions::ID
                | bm::ListOS::ID
                | bm::ListServerEvents::ID
                | bm::ListServers::ID
                | bm::ListSettings::ID
        )
    {
        return Err(ContractError::Route);
    }
    spec.key
        .strip_prefix("baremetal/v1/Api/")
        .filter(|action| *action != "UpdateIP")
        .ok_or(ContractError::Route)
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let operation = action(spec)?;
    let Approval::Metal(v) = intent.approval else {
        return Err(ContractError::Intent);
    };
    if v.operation != spec.key {
        return Err(ContractError::Intent);
    }
    if Some(s.account()) != v.account
        || s.destination.locality() != Locality::Zonal(v.zone.ok_or(ContractError::Intent)?)
    {
        return Err(ContractError::Scope);
    }
    let mut ids = v.path.iter();
    for field in s.fields {
        let name = field.field.name;
        if name.ends_with("_id")
            && !(operation == "CreateFlexibleIP"
                && name == "server_id"
                && matches!(field.part, Part::Null))
        {
            uuid(field.part.text()?)?;
        }
        if field.field.location == Location::Path && Some(&field.part.text()?) != ids.next() {
            return Err(ContractError::Scope);
        }
    }
    if ids.next().is_some() {
        return Err(ContractError::Scope);
    }
    if spec.owner == 38 {
        network::request(s, spec, operation, v)
    } else {
        request::check(s, operation, v)
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let operation = action(spec)?;
    if spec.owner == 38 {
        network::result(s, spec, operation, data)
    } else {
        response::check(s, spec, operation, data)
    }
}

fn uuid(s: &str) -> Result<()> {
    ResourceId::new(s)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn required<'a>(s: Subject<'a>, key: &str) -> Result<&'a str> {
    s.get(key).ok_or(ContractError::Missing)?.text()
}

fn object<'a>(s: Subject<'a>, input: &'a Part<'a>) -> Result<Subject<'a>> {
    let Part::Object(fields) = input else {
        return Err(ContractError::Value);
    };
    Ok(Subject { fields, ..s })
}

fn array<'a>(s: Subject<'a>, key: &str, max: usize) -> Result<&'a [Part<'a>]> {
    match s.get(key) {
        None => Ok(&[]),
        Some(Part::Array(values)) if values.len() <= max => Ok(values),
        Some(Part::Array(_)) => Err(ContractError::Limit),
        _ => Err(ContractError::Value),
    }
}

fn strings<'a>(
    s: Subject<'a>,
    key: &str,
    limit: usize,
    validate: fn(&str) -> Result<()>,
) -> Result<&'a [Part<'a>]> {
    let items = array(s, key, limit)?;
    for (index, item) in items.iter().enumerate() {
        let text = item.text()?;
        validate(text)?;
        if items.iter().take(index).any(|p| p.text() == Ok(text)) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(items)
}

fn selected(items: &[Part<'_>], expected: &[&str]) -> Result<()> {
    if items.len() != expected.len()
        || !items
            .iter()
            .zip(expected)
            .all(|(item, key)| item.text() == Ok(*key))
    {
        return Err(ContractError::Intent);
    }
    Ok(())
}

fn confirm(enabled: bool) -> Result<()> {
    if !enabled {
        return Err(ContractError::Intent);
    }
    Ok(())
}

fn label(value: &str, limit: usize) -> Result<()> {
    if value.len() > limit {
        return Err(ContractError::Limit);
    }
    if value.trim().is_empty() || value.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn hostname(value: &str) -> Result<()> {
    label(value, 253)?;
    if value.split('.').any(|p| {
        p.is_empty()
            || p.len() > 63
            || p.starts_with('-')
            || p.ends_with('-')
            || !p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn description(s: Subject<'_>) -> Result<()> {
    if let Some(Part::Text(value)) = s.get("description") {
        if value.len() > 1020 || value.chars().count() > 255 {
            return Err(ContractError::Limit);
        }
        if value.contains('\0') {
            return Err(ContractError::Value);
        }
    }
    if !matches!(s.get("tags"), None | Some(Part::Null)) {
        strings(s, "tags", 50, |v| label(v, 128))?;
    }
    Ok(())
}

fn zone(s: Subject<'_>) -> Result<Zone> {
    let Locality::Zonal(zone) = s.destination.locality() else {
        return Err(ContractError::Route);
    };
    Ok(zone)
}

fn project(s: Subject<'_>) -> Result<&str> {
    s.account()
        .project()
        .map(ProjectId::as_str)
        .ok_or(ContractError::Scope)
}

fn scoped(s: Subject<'_>) -> Result<()> {
    let project = project(s)?;
    if required(s, "project_id")? != project || s.get("organization_id").is_some() {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn identity(s: Subject<'_>, item: &Value) -> Result<()> {
    equal(item.required("zone")?, zone(s)?.as_str())?;
    check_account(s.account(), item)?;
    item.required("id")?.with_text(uuid)??;
    Ok(())
}

fn member(s: Subject<'_>, item: &Value) -> Result<()> {
    identity(s, item)?;
    equal(item.required("project_id")?, project(s)?)
}
