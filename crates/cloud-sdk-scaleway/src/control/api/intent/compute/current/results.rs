use super::*;

/// JSON results only. Empty 204 operations have no synthetic resource.
pub(super) fn validate(s: Subject<'_>, action: &str, data: &Value) -> Result<()> {
    match action {
        "UpdateDedicatedPool" => alpha::one(s, data, "dedicated-pools", "dedicated_pool_id"),
        "UpdatePlacementGroup" => alpha::one(s, data, "placement-groups", "placement_group_id"),
        "CreatePlacementGroup" => created(s, data, "placement-groups", &["name", "policy_type"]),
        "CreatePrivateNetworkInterface" => created(
            s,
            data,
            "private-network-interfaces",
            &["private_network_id", "server_id", "security_group_id"],
        ),
        "UpdatePrivateNetworkInterface" | "DetachAndDeletePrivateNetworkInterface" => alpha::one(
            s,
            data,
            "private-network-interfaces",
            "private_network_interface_id",
        ),
        "CreateSecurityGroup" => created(s, data, "security-groups", &["name"]),
        "UpdateSecurityGroup" => alpha::one(s, data, "security-groups", "security_group_id"),
        "AddSecurityGroupRules" | "SetSecurityGroupRules" | "UpdateSecurityGroupRule" => {
            rules::results(s, data, action)
        }
        "CreateSnapshot" | "ImportSnapshotFromObjectStorage" => created(
            s,
            data,
            "snapshots",
            &["name", "base_volume_id", "volume_type", "size"],
        ),
        "UpdateSnapshot" | "ExportSnapshotToObjectStorage" => {
            alpha::one(s, data, "snapshots", "snapshot_id")
        }
        "CreateVolume" => created(
            s,
            data,
            "volumes",
            &["name", "volume_type", "base_snapshot_id", "size"],
        ),
        "UpdateVolume" => alpha::one(s, data, "volumes", "volume_id"),
        "CreateTemplate" => created(s, data, "templates", &["name", "server_type"]),
        "UpdateTemplate" => alpha::one(s, data, "templates", "template_id"),
        "CreateServer" | "CreateServerFromTemplate" => created(
            s,
            data,
            "servers",
            &[
                "name",
                "server_type",
                "placement_group_id",
                "dedicated_pool_id",
            ],
        ),
        "UpdateServer"
        | "AttachServerFileSystem"
        | "AttachServerIP"
        | "AttachServerPrivateNetworkInterface"
        | "AttachServerVolume"
        | "DetachServerFileSystem"
        | "DetachServerIP"
        | "DetachServerPrivateNetworkInterface"
        | "DetachServerVolume"
        | "PauseServer"
        | "RebootServer"
        | "SetServerDefaultIP"
        | "StartServer"
        | "StartSpotServer"
        | "StopServer"
        | "StopAndDeleteServer" => alpha::one(s, data, "servers", "server_id"),
        _ => Err(ContractError::Route),
    }
}

fn created(s: Subject<'_>, data: &Value, kind: &str, fields: &[&str]) -> Result<()> {
    alpha::resource(s, data, kind)?;
    for field in fields {
        if let Some(expected) = BodyFields(s.fields).value(field) {
            echo(data.required(field)?, expected)?;
        }
    }
    Ok(())
}
