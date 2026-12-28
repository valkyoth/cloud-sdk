"""C71: dedicated inference and global consumption controls, not AI execution."""

# The API currently requires a fixed pool. Do not rely on defaults for
# billable capacity. EULA acceptance remains conditional on the checked model.
# UpdateEndpoint has just one parameter and no documented null reset.
REQUIRED = {
    "inference/v1/Api/CreateDeployment": "min_size max_size",
    "inference/v1/Api/UpdateEndpoint": "disable_auth",
    "generative_apis/v1/Api/SetConsumptionLimits": "model_id project_id limits",
}
