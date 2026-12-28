"""Elastic Metal body operands beyond schema-required fields."""

REQUIRED = {
    "baremetal/v1/Api/BatchCreateServers": "common_configuration servers",
    "baremetal/v1/Api/ValidatePartitioningSchema": "partitioning_schema offer_id os_id",
    "baremetal/v1/Api/UpdateServerCommitment": "auto_renewal",
    "baremetal/v1/Api/UpgradeServerCommitment": "period",
    "baremetal/v1/Api/UpdateSetting": "enabled",
    "baremetal/v1/Api/UpdateIP": "reverse",
    "flexible_ip/v1alpha1/Api/MoveMACAddr": "dst_fip_id",
}
