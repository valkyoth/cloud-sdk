"""Reviewed additions to the Kubernetes v1 input contract."""

# The pinned Go SDK (38737a87) defaults placement and supports a zero
# size. Never infer these choices, which affect exposure and charges.
# Keep the schema's exactly-one project/organization selector. An empty
# replacement must be explicitly supplied; it cannot be inferred from {}.
REQUIRED = {
    "k8s/v1/Api/CreateCluster": "type name version cni",
    "k8s/v1/Api/CreatePool": (
        "name node_type autoscaling size autohealing zone public_ip_disabled"
    ),
    "k8s/v1/Api/AddClusterACLRules": "acls",
    "k8s/v1/Api/SetClusterACLRules": "acls",
    "k8s/v1/Api/SetClusterType": "type",
    "k8s/v1/Api/SetPoolLabels": "labels",
    "k8s/v1/Api/SetPoolTaints": "taints",
    "k8s/v1/Api/SetPoolStartupTaints": "startup_taints",
    "k8s/v1/Api/UpgradeCluster": "version upgrade_pools",
    "k8s/v1/Api/UpgradePool": "version",
}
