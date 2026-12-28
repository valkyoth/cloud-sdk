//! Instance v2alpha1 (Api and VolumeApi). No fallback to a v1 action.

use super::*;
use ComputeEffect as Effect;
use ServerPower::{Paused, Running, Stopped};

mod design;
mod results;
mod rules;

pub(super) fn request(s: Subject<'_>, action: &str, review: &ComputeIntent<'_>) -> Result<()> {
    let b = BodyFields(s.fields);
    b.check(s, review)?;
    if action == "UpdateDedicatedPool" {
        return organization(s).map(|_| ());
    }
    project(s)?;
    match action {
        "CreateServer"
        | "UpdateServer"
        | "CreateTemplate"
        | "UpdateTemplate"
        | "CreateServerFromTemplate" => design::check(s, b, action, review),
        "CreatePlacementGroup"
        | "UpdatePlacementGroup"
        | "DeletePlacementGroup"
        | "DeleteTemplate"
        | "DeleteUserData"
        | "DeleteTemplateUserData"
        | "DeleteSnapshot"
        | "UpdateSnapshot"
        | "CreateSnapshot" => Ok(()),
        "SetServerCloudInit" | "SetTemplateCloudInit" | "SetUserData" | "SetTemplateUserData" => {
            match b.get("content") {
                Some(Part::Bytes(bytes)) if !bytes.is_empty() => Ok(()),
                _ => Err(ContractError::Missing),
            }
        }
        "DeleteVolume" => review.relationship(path(s, "volume_id")?, None),
        "CreateVolume" => design::volume(b, b.require("volume_type")?),
        "UpdateVolume" => b.resize(review),
        "ExportSnapshotToObjectStorage" | "ImportSnapshotFromObjectStorage" => {
            b.storage(s, "object_key", review)
        }
        "CreateSecurityGroup"
        | "UpdateSecurityGroup"
        | "DeleteSecurityGroup"
        | "AddSecurityGroupRules"
        | "SetSecurityGroupRules"
        | "DeleteSecurityGroupRules"
        | "UpdateSecurityGroupRule" => rules::check(b, action, review),
        "CreatePrivateNetworkInterface" | "UpdatePrivateNetworkInterface" => {
            if b.has("security_group_id") {
                review.require(Effect::NetworkPolicy)?;
            }
            Ok(())
        }
        "DeletePrivateNetworkInterface" => {
            review.relationship(path(s, "private_network_interface_id")?, None)
        }
        "DetachAndDeletePrivateNetworkInterface" => {
            let Some((_, Some(server))) = review.attached else {
                return Err(ContractError::Intent);
            };
            id(server)?;
            review.relationship(path(s, "private_network_interface_id")?, Some(server))?;
            review.require(Effect::Cascade)
        }
        "PauseServer"
        | "RebootServer"
        | "StartServer"
        | "StartSpotServer"
        | "StopServer"
        | "DeleteServer"
        | "StopAndDeleteServer" => lifecycle(s, action, review),
        "AttachServerFileSystem"
        | "DetachServerFileSystem"
        | "AttachServerIP"
        | "DetachServerIP"
        | "SetServerDefaultIP"
        | "AttachServerPrivateNetworkInterface"
        | "DetachServerPrivateNetworkInterface"
        | "AttachServerVolume"
        | "DetachServerVolume" => attachment(s, b, action, review),
        _ => Err(ContractError::Route),
    }
}

fn path<'a>(s: Subject<'a>, field: &str) -> Result<&'a str> {
    s.path(field).ok_or(ContractError::Missing)?.text()
}

fn lifecycle(s: Subject<'_>, action: &str, review: &ComputeIntent<'_>) -> Result<()> {
    let allowed = match action {
        "PauseServer" => review.power()? == Running,
        "RebootServer" | "StopServer" => matches!(review.power()?, Running | Paused),
        "StartServer" => matches!(review.power()?, Stopped | Paused),
        "StartSpotServer" => review.power()? == Stopped,
        "DeleteServer" | "StopAndDeleteServer" => {
            review.require(Effect::Cascade)?;
            // DELETE has query selectors; stop-and-delete has nullable JSON.
            // Never silently fall back to the service's defaults on a null or [].
            for field in [
                "delete_all_ips",
                "delete_ip_ids",
                "delete_all_volumes",
                "delete_volume_ids",
                "keep_all_private_nics",
                "delete_private_nic_ids",
            ] {
                match s.get(field) {
                    Some(Part::Null) => return Err(ContractError::Value),
                    Some(Part::Array(items)) if items.is_empty() => {
                        return Err(ContractError::Missing);
                    }
                    _ => {}
                }
            }
            matches!(
                (action, review.can_remove()?),
                ("DeleteServer", Stopped) | ("StopAndDeleteServer", Running | Paused)
            )
        }
        _ => return Err(ContractError::Route),
    };
    allowed.then_some(()).ok_or(ContractError::Combination)
}

fn attachment(
    s: Subject<'_>,
    b: BodyFields<'_>,
    action: &str,
    review: &ComputeIntent<'_>,
) -> Result<()> {
    let server = path(s, "server_id")?;
    let field = match action {
        "AttachServerFileSystem" | "DetachServerFileSystem" => "filesystem_id",
        "AttachServerIP" | "DetachServerIP" | "SetServerDefaultIP" => "ip_id",
        "AttachServerPrivateNetworkInterface" | "DetachServerPrivateNetworkInterface" => {
            "private_network_interface_id"
        }
        "AttachServerVolume" | "DetachServerVolume" => "volume_id",
        _ => return Err(ContractError::Route),
    };
    let resource = b.require(field)?;
    if b.flag("boot_volume") == Some(true) {
        review.require(Effect::Replace)?;
        if review.power()? != Stopped || b.text("volume_type")? == Some("scratch") {
            return Err(ContractError::Combination);
        }
    }
    if b.flag("move_allowed") == Some(true) {
        review.require(Effect::Move)?;
        let Some((_, Some(old))) = review.attached else {
            return Err(ContractError::Intent);
        };
        id(old)?;
        if old == server {
            return Err(ContractError::Combination);
        }
        return review.relationship(resource, Some(old));
    }
    if action.starts_with("Attach") {
        review.relationship(resource, None)
    } else {
        review.relationship(resource, Some(server))
    }
}

pub(super) fn response(s: Subject<'_>, action: &str, data: &Value) -> Result<()> {
    results::validate(s, action, data)
}
