"""Additional reviewed serverless constructor operands, keyed by wire identity."""

REQUIRED = {
    # C43. Bind the namespace to the selected project, make exposure explicit
    # instead of accepting the public default, and disallow perpetual tokens.
    "functions/v1beta1/Api/CreateNamespace": "name project_id",
    "functions/v1beta1/Api/CreateFunction": "privacy",
    "functions/v1beta1/Api/CreateToken": "expires_at",
}
