"""C53 explicit billing, placement, exposure and privilege decisions."""

REQUIRED = {
    # No implicit project, topology, endpoint visibility or admin role.
    "datawarehouse/v1beta1/Api/CreateDeployment": (
        "project_id version replica_count shard_count endpoints ram_per_cpu"
    ),
    "datawarehouse/v1beta1/Api/CreateEndpoint": "endpoint",
    "datawarehouse/v1beta1/Api/CreateUser": "is_admin",
    # Select both roles, notebook exposure and persistent volume explicitly.
    "datalab/v1beta1/Api/CreateDatalab": "project_id main worker has_notebook total_storage",
    # Explicit bound for remote execution, including recurring runs.
    "data_orchestrator/v1alpha2/Api/CreateWorkflowDefinition": "workflow_timeout",
}
