"""Explicit operands for the Phoenix and linked-account mutation contracts."""

# Additive to schema and SDK-required fields. No ambient project, unknown MAC
# type, implicit collection reset or unreviewed VLAN selection. The value 0
# is a valid explicit VLAN. Empty tag/DNS lists require replacement review.
REQUIRED = {
    "dedibox/v1/Api/AttachFailoverIPToMacAddress": "type",
    "dedibox/v1/Api/CreateFailoverIPs": "project_id",
    "dedibox/v1/Api/CreateServer": "project_id",
    "dedibox/v1/Api/UpdateServerTags": "tags",
    "dedibox/v1/IPv6BlockApi/CreateIPv6Block": "project_id",
    "dedibox/v1/IPv6BlockApi/UpdateIPv6Block": "nameservers",
    "dedibox/v1/RpnV1Api/UpdateRpnGroupName": "name",
    "dedibox/v1/RpnV2Api/UpdateRpnV2GroupName": "name",
    "dedibox/v1/RpnV2Api/UpdateRpnV2VlanForMembers": "vlan",
}
