"""Make vault creation and destructive defaults explicit, including rotation zero."""

REQUIRED = {
    "key_manager/v1alpha1/Api/CreateKey":
        "project_id usage unprotected origin protection_level",
    "key_manager/v1alpha1/Api/DeleteKeyMaterial": "key_rotation_index",
    "key_manager/v1alpha1/Api/GenerateKeyMaterialImportParameters": "wrapping_algorithm",
    "secret_manager/v1beta1/Api/AddSecretOwner": "product",
    "secret_manager/v1beta1/Api/CreateSecret": "project_id name type path protected",
    "key_manager/v1alpha1/Api/GenerateDataKey": "algorithm without_plaintext",
    "secret_manager/v1beta1/Api/CreateSecretVersion": "disable_previous",
}
