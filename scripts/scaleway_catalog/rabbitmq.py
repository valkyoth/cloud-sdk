"""MessageQ operands. PATCH metadata and upgrade targets are checked as groups."""

REQUIRED = {
    # Explicit project, reviewed capacity, initial administrator and access.
    # The quickstart's node_amount is not the schema or SDK field node_count.
    "messageq/v1alpha1/Api/CreateDeployment": (
        "project_id name node_count node_type user_name password volume endpoints version"
    ),
    "messageq/v1alpha1/Api/CreateEndpoint": "deployment_id endpoint_spec",
    "messageq/v1alpha1/Api/CreateUser": "username password",
    "messageq/v1alpha1/Api/UpdateUser": "password",
}
