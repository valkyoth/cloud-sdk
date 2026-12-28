"""Extra mandatory Instance and Autoscaling request body fields, by ledger ID."""

# C18 reads have no body. Query, path and schema requirements belong to the projection.
# C19: SDK-generated names are explicit here; no local name generation, inferred
# destructive options, or empty selector/replacement bodies. Conditional groups
# (e.g. volume source versus object import) are checked with the actual values.
REQUIRED: dict[str, str] = {
    "instance/v1/Api/CheckBlockMigrationOrganizationQuotas": "organization",
    "instance/v1/Api/CreateImage": "name",
    "instance/v1/Api/SetImage": "name arch from_server public root_volume",
    "instance/v1/Api/CreateIp": "type",
    "instance/v1/Api/CreatePlacementGroup": "name",
    "instance/v1/Api/SetPlacementGroup": "name policy_mode policy_type",
    "instance/v1/Api/CreateSecurityGroup": "description stateful",
    "instance/v1/Api/SetSecurityGroup": (
        "name description stateful enable_default_security inbound_default_policy "
        "outbound_default_policy project_default"
    ),
    "instance/v1/Api/SetSecurityGroupRule": (
        "id protocol direction action ip_range position editable"
    ),
    "instance/v1/Api/SetSecurityGroupRules": "rules",
    "instance/v1/Api/ServerAction": "action",
    "instance/v1/Api/AttachServerFileSystem": "filesystem_id",
    "instance/v1/Api/DetachServerFileSystem": "filesystem_id",
    "instance/v1/Api/AttachServerVolume": "volume_id",
    "instance/v1/Api/DetachServerVolume": "volume_id",
    "instance/v1/Api/CreateSnapshot": "name",
    "instance/v1/Api/SetSnapshot": "id name volume_type size state",
    "instance/v1/Api/ExportSnapshot": "bucket key",
    "instance/v1/Api/CreateVolume": "name volume_type",
    "instance/v1/Api/SetVolume": "name volume_type size state",
}
