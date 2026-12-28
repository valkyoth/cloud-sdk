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
    # C20: projects are explicit, even where an SDK supplies a profile default.
    # Keep destructive flags and resource types explicit. The nested runtime
    # checks distinguish conditional fields from required constructor inputs.
    "instance/v2alpha1/Api/CreatePlacementGroup": "project_id name policy_type",
    "instance/v2alpha1/Api/CreatePrivateNetworkInterface": "private_network_id project_id",
    "instance/v2alpha1/Api/DeleteSecurityGroupRules": "security_group_rule_ids",
    "instance/v2alpha1/Api/AddSecurityGroupRules": "security_group_id security_group_rules",
    "instance/v2alpha1/Api/SetSecurityGroupRules": "security_group_id security_group_rules",
    "instance/v2alpha1/Api/CreateSecurityGroup": (
        "name description disable_default_rules project_id project_default "
        "inbound_default_action outbound_default_action stateless"
    ),
    "instance/v2alpha1/Api/CreateServer": "project_id name server_type",
    "instance/v2alpha1/Api/AttachServerFileSystem": "filesystem_id",
    "instance/v2alpha1/Api/AttachServerIP": "ip_id default move_allowed",
    "instance/v2alpha1/Api/AttachServerPrivateNetworkInterface": "private_network_interface_id",
    "instance/v2alpha1/Api/AttachServerVolume": "volume_id volume_type boot_volume",
    "instance/v2alpha1/Api/DetachServerFileSystem": "filesystem_id",
    "instance/v2alpha1/Api/DetachServerIP": "ip_id",
    "instance/v2alpha1/Api/DetachServerPrivateNetworkInterface": "private_network_interface_id",
    "instance/v2alpha1/Api/DetachServerVolume": "volume_id",
    "instance/v2alpha1/Api/SetServerDefaultIP": "ip_id",
    "instance/v2alpha1/Api/SetServerCloudInit": "content",
    "instance/v2alpha1/Api/SetUserData": "content",
    "instance/v2alpha1/Api/CreateTemplate": (
        "project_id name server_type public_ip_v4_count public_ip_v6_count"
    ),
    "instance/v2alpha1/Api/CreateServerFromTemplate": "name",
    "instance/v2alpha1/Api/SetTemplateCloudInit": "content",
    "instance/v2alpha1/Api/SetTemplateUserData": "content",
    "instance/v2alpha1/VolumeApi/CreateSnapshot": "project_id name base_volume_id public",
    "instance/v2alpha1/VolumeApi/ImportSnapshotFromObjectStorage": (
        "project_id name bucket object_key volume_type"
    ),
    "instance/v2alpha1/VolumeApi/ExportSnapshotToObjectStorage": "bucket object_key",
    "instance/v2alpha1/VolumeApi/CreateVolume": "project_id name volume_type",
    "autoscaling/v1alpha2/Api/CreateGroup": "project_id name template_id scaling_policy_spec",
}
