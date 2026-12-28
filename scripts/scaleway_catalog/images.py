"""Reviewed C28 Registry body requirements in addition to the public schemas."""

# CreateNamespace has project/organization alternatives. Namespace and KMS
# patches admit multiple combinations. Enforce those relations at preparation.
REQUIRED = {
    "registry/v1/Api/UpdateImage": "visibility",
}
