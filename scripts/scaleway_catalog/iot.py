"""C58: explicit security policy and data decisions beyond schema requirements."""

# Reject implicit permissive defaults for new devices and unnamed export routes.
# Route config selection and filter-set completeness are checked at preparation.
# A twin PUT may create a document; require a version on relative PATCH only.
REQUIRED = {
    "iot/v1/Api/CreateDevice": "allow_insecure allow_multiple_connections message_filters",
    "iot/v1/Api/CreateRoute": "name hub_id topic",
    "iot/v1/Api/PutTwinDocument": "data",
    "iot/v1/Api/PatchTwinDocument": "version data",
}
