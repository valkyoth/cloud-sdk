//! C49: MongoDB management only. No driver protocol or endpoint following.

use super::*;
use crate::control::mongodb::{v1::api as v1, v1alpha1::api as alpha};
use crate::identity::{Region, ResourceId, Srn};
use crate::wire::{json::Kind as Json, scalar::Timestamp};
use MongoDbChange as Change;
use check::*;
pub use review::{MongoDbChange, MongoDbReview};
use review::{approval, bound};

mod access;
mod backups;
mod catalog;
mod check;
mod instances;
mod maintenance;
mod networks;
mod review;
mod source;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Track {
    Stable,
    Alpha,
}

impl Track {
    fn key(self, stable: &'static str, alpha: &'static str) -> &'static str {
        match self {
            Self::Stable => stable,
            Self::Alpha => alpha,
        }
    }

    fn nodes(self) -> &'static str {
        self.key("node_amount", "node_number")
    }

    fn size(self) -> &'static str {
        self.key("size_bytes", "size")
    }
}

fn contract(s: Subject<'_>, spec: &Spec) -> Result<(Track, &'static str)> {
    if spec.service.as_str() != "mongodb" || spec.experimental || spec.owner != 49 {
        return Err(ContractError::Route);
    }
    let (track, prefix) = match spec.version {
        ApiVersion::V1 => (Track::Stable, "mongodb/v1/Api/"),
        ApiVersion::V1Alpha1 => (Track::Alpha, "mongodb/v1alpha1/Api/"),
        _ => return Err(ContractError::Route),
    };
    let op = spec.key.strip_prefix(prefix).ok_or(ContractError::Route)?;
    match op {
        "GetInstance"
        | "ListInstances"
        | "CreateInstance"
        | "DeleteInstance"
        | "UpdateInstance"
        | "UpgradeInstance"
        | "GetInstanceCertificate"
        | "CreateEndpoint"
        | "DeleteEndpoint"
        | "ListUsers"
        | "CreateUser"
        | "UpdateUser"
        | "SetUserRole"
        | "DeleteUser"
        | "ListSnapshots"
        | "CreateSnapshot"
        | "GetSnapshot"
        | "UpdateSnapshot"
        | "DeleteSnapshot"
        | "RestoreSnapshot"
        | "ListNodeTypes"
        | "ListVersions" => {}
        "ListDatabases" | "ListMaintenances" | "GetMaintenance" | "ApplyMaintenance"
            if track == Track::Stable => {}
        _ => return Err(ContractError::Route),
    }
    spec.verify(s.destination)?;
    if s.account().project().is_none() {
        return Err(ContractError::Scope);
    }
    Ok((track, op))
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let (t, op) = contract(s, spec)?;
    inputs(s)?;
    match op {
        "GetInstance" | "ListNodeTypes" | "ListVersions" => return Ok(()),
        "ListInstances" => return require_project(s),
        "ListSnapshots" => require_project(s)?,
        _ => {}
    }
    let r = bound(s, spec, intent)?;
    if op == "ListSnapshots" && s.query("instance_id").is_none() {
        let ids = r.inventory.ok_or(ContractError::Intent)?;
        return limit(ids.len(), 4096);
    }
    if let ("CreateInstance", Some(Change::CreateInstance { public })) = (op, r.effect) {
        return instances::create(s, t, r, public);
    }
    let parent = source::parent(s, t, r)?;
    if matches!(op, "UpdateInstance" | "UpgradeInstance") {
        // Verify that we can check the post-change exposure before sending.
        source::endpoints(r, |_, _| Ok(()))?;
    }
    if let Some(id) = s.get("instance_id") {
        observed(parent.id, id.text()?)?;
    }
    // A retained backup may outlive the source. It is not authority for
    // a live mutation of a locked, provisioning or deleting instance.
    if spec.precondition && !matches!(op, "UpdateSnapshot" | "DeleteSnapshot" | "RestoreSnapshot") {
        parent.ready()?;
    }
    match (op, r.effect) {
        (
            "GetInstanceCertificate"
            | "ListUsers"
            | "ListDatabases"
            | "ListMaintenances"
            | "GetMaintenance"
            | "GetSnapshot"
            | "ListSnapshots",
            None,
        )
        | ("DeleteInstance", Some(Change::DeleteInstance)) => Ok(()),
        ("UpdateInstance", Some(Change::UpdateInstance { schedule })) => {
            instances::update(s, schedule)
        }
        ("UpgradeInstance", Some(Change::UpgradeInstance)) => instances::upgrade(s, t, r, parent),
        ("CreateEndpoint", Some(Change::CreateEndpoint { public })) => {
            networks::create(s, t, public)
        }
        ("DeleteEndpoint", Some(Change::DeleteEndpoint { last })) => source::disconnect(s, r, last),
        ("CreateUser", Some(Change::CreateUser)) => access::user_request(s),
        ("UpdateUser", Some(Change::UpdateUser)) | ("DeleteUser", Some(Change::DeleteUser)) => {
            access::user_request(s)?;
            access::existing(s, t, r, None)
        }
        (
            "SetUserRole",
            Some(Change::ReplaceRoles {
                elevated,
                revoke_all,
            }),
        ) => {
            access::existing(s, t, r, None)?;
            access::roles(s, t, elevated, revoke_all)
        }
        ("CreateSnapshot", Some(Change::CreateSnapshot { now })) => backups::expiry(s, now),
        ("UpdateSnapshot", Some(Change::UpdateSnapshot { .. }))
        | ("DeleteSnapshot", Some(Change::DeleteSnapshot))
        | ("RestoreSnapshot", Some(Change::Restore { .. })) => backups::modify(s, t, r, parent),
        ("ApplyMaintenance", Some(Change::ApplyMaintenance(m))) => maintenance::apply(s, parent, m),
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let (t, op) = contract(s, spec)?;
    if let Some(pages) = spec.pages {
        let items = data.required(pages.name)?.array()?;
        limit(items.len(), pages.maximum as usize)?;
        let key = match op {
            "ListInstances" | "ListSnapshots" | "ListMaintenances" => "id",
            "ListNodeTypes" | "ListUsers" | "ListDatabases" => "name",
            "ListVersions" => "version",
            _ => return Err(ContractError::Route),
        };
        unique(items, key)?;
        for item in items {
            check_account(s.account(), item)?;
            checked(s, t, op, item)?;
        }
        return Ok(());
    }
    checked(s, t, op, data)
}

fn checked(s: Subject<'_>, t: Track, op: &str, data: &Value) -> Result<()> {
    reject_secrets(data)?;
    if let Some(value) = data.get("region")? {
        region(s, value)?;
    }
    if let (Some(parent), Some(value)) = (s.get("instance_id"), data.get("instance_id")?) {
        echo(value, parent)?;
    }
    match op {
        "ListInstances" | "GetInstance" | "CreateInstance" | "UpdateInstance"
        | "DeleteInstance" | "UpgradeInstance" | "RestoreSnapshot" => {
            instances::check(s, t, op, data)
        }
        "ListUsers" | "CreateUser" | "UpdateUser" | "SetUserRole" => access::user(s, t, op, data),
        "GetInstanceCertificate" => access::certificate(data),
        "ListDatabases" => data.required("name")?.with_text(access::database)?,
        "CreateEndpoint" => networks::created(s, t, data),
        "ListSnapshots" | "GetSnapshot" | "CreateSnapshot" | "UpdateSnapshot"
        | "DeleteSnapshot" => backups::check(s, t, op, data),
        "GetMaintenance" | "ApplyMaintenance" | "ListMaintenances" => maintenance::check(s, data),
        "ListNodeTypes" => catalog::node(s, t, data),
        "ListVersions" => catalog::version(s, t, data),
        // The two empty 204 contracts never enter JSON decoding.
        _ => Err(ContractError::Route),
    }
}
