//! Principal Instance v1 mutations. The raw user-data entry is handled by
//! the shared control transport; this module handles the JSON and empty calls.

use super::*;
use ComputeEffect as Effect;
use ServerPower::{Running, Stopped, StoppedInPlace};

mod disks;
mod results;
mod rules;
mod servers;

pub(super) fn request(s: Subject<'_>, action: &str, review: &ComputeIntent<'_>) -> Result<()> {
    let b = BodyFields(s.fields);
    b.check(s, review)?;
    match action {
        "CheckBlockMigrationOrganizationQuotas" => {
            organization(s)?;
            return Ok(());
        }
        "CreateImage"
        | "CreateIp"
        | "CreatePlacementGroup"
        | "CreateSecurityGroup"
        | "CreateServer"
        | "CreateVolume"
        | "CreateSnapshot" => {
            // The Organization arm chooses that Organization's default project.
            // A project-bound caller may not silently take this path.
            if s.account().project().is_some() {
                b.require("project")?;
            } else {
                b.require("organization")?;
            }
        }
        _ => {
            project(s)?;
        }
    }
    match action {
        "CreateServer" | "UpdateServer" | "DeleteServer" | "ServerAction" => {
            servers::change(s, b, action, review)
        }
        "AttachServerFileSystem"
        | "DetachServerFileSystem"
        | "AttachServerVolume"
        | "DetachServerVolume" => servers::attachment(s, b, action, review),
        "DeleteVolume" => review.relationship(path(s, "volume_id")?, None),
        "CreateVolume" | "UpdateVolume" | "SetVolume" | "CreateSnapshot" | "SetSnapshot"
        | "ExportSnapshot" | "CreateImage" | "UpdateImage" | "SetImage" => {
            disks::change(s, b, action, review)
        }
        "PlanBlockMigration" | "ApplyBlockMigration" => disks::migration(s, b, action, review),
        "CreateSecurityGroupRule"
        | "SetSecurityGroupRule"
        | "SetSecurityGroupRules"
        | "UpdateSecurityGroupRule"
        | "DeleteSecurityGroupRule" => rules::change(s, b, action, review),
        "CreateSecurityGroup"
        | "SetSecurityGroup"
        | "UpdateSecurityGroup"
        | "DeleteSecurityGroup" => rules::group(b, action, review),
        "SetPlacementGroupServers" | "UpdatePlacementGroupServers" => {
            review.require(Effect::Replace)
        }
        "DeleteIp" => review.relationship(path(s, "ip")?, None),
        "ReleaseIpToIpam" => review.relationship(path(s, "ip_id")?, None),
        "CreateIp" | "UpdateIp" => flexible_ip(s, b, review),
        "CreatePrivateNIC" => id(b.require("private_network_id")?),
        "DeletePrivateNIC" => {
            review.relationship(path(s, "private_nic_id")?, Some(path(s, "server_id")?))
        }
        "DeleteImage"
        | "DeleteSnapshot"
        | "DeleteServerUserData"
        | "CreatePlacementGroup"
        | "SetPlacementGroup"
        | "DeletePlacementGroup"
        | "UpdatePlacementGroup"
        | "UpdatePrivateNIC"
        | "UpdateSnapshot" => Ok(()),
        _ => Err(ContractError::Route),
    }
}

fn path<'a>(s: Subject<'a>, name: &str) -> Result<&'a str> {
    s.path(name).ok_or(ContractError::Missing)?.text()
}

fn flexible_ip(s: Subject<'_>, b: BodyFields<'_>, review: &ComputeIntent<'_>) -> Result<()> {
    if let Some(domain) = b.text("reverse")? {
        let domain = domain.strip_suffix('.').unwrap_or(domain);
        if domain.len() > 253
            || domain.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
        {
            return Err(ContractError::Value);
        }
    }
    if let Some(ip) = s.path("ip")
        && b.has("server")
    {
        let Some((resource, observed)) = review.attached else {
            return Err(ContractError::Intent);
        };
        if resource != ip.text()? {
            return Err(ContractError::Intent);
        }
        if let Some(old) = observed {
            id(old)?;
            if b.text("server")?.is_some_and(|new| new != old) {
                review.require(Effect::Move)?;
            }
        } else if b.text("server")?.is_none() {
            return Err(ContractError::Combination);
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, action: &str, data: &Value) -> Result<()> {
    results::validate(s, action, data)
}
