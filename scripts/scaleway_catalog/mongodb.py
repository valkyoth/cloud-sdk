"""C49: additional explicit MongoDB management request decisions."""

# Require explicit disk and exposure (including [] for auto-generation)
# per both quickstarts. Never clear grants through omission, or
# approve an empty password rotation. The alpha upgrade has only one arm.
# v1 UpgradeInstance is an exclusive choice, checked by the runtime.
REQUIRED = {
    "mongodb/v1/Api/CreateInstance": "volume endpoints",
    "mongodb/v1/Api/SetUserRole": "roles",
    "mongodb/v1/Api/UpdateUser": "password",
    "mongodb/v1alpha1/Api/CreateInstance": "volume endpoints",
    "mongodb/v1alpha1/Api/SetUserRole": "roles",
    "mongodb/v1alpha1/Api/UpdateUser": "password",
    "mongodb/v1alpha1/Api/UpgradeInstance": "volume_size",
}
