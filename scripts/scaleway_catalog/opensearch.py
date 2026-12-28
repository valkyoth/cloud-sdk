"""SearchDB operands. Review node aliases and upgrade one-ofs at runtime."""

REQUIRED = {
    # Never infer the project, credentials, per-node capacity or public access.
    "searchdb/v1alpha1/Api/CreateDeployment": (
        "project_id name node_type user_name password volume endpoints version"
    ),
    "searchdb/v1alpha1/Api/CreateEndpoint": "deployment_id endpoint_spec",
    "searchdb/v1alpha1/Api/CreateUser": "username password",
    "searchdb/v1alpha1/Api/UpdateUser": "password",
}
