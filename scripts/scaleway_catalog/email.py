"""C62: Transactional Email v1alpha1, in addition to SDK and schema fields."""

# No implicit profile, recipient, suppression kind, published event set or
# subscription. Text and HTML are alternatives checked together at runtime.
# Presence of a nullable PATCH field does not authorize an unspecified reset.
REQUIRED = {
    "transactional_email/v1alpha1/Api/BulkCreateBlocklists": "domain_id emails type",
    "transactional_email/v1alpha1/Api/CreateDomain": "project_id domain_name",
    "transactional_email/v1alpha1/Api/CreateEmail": "to subject project_id",
    "transactional_email/v1alpha1/Api/CreateWebhook": "domain_id project_id name event_types sns_arn",
    "transactional_email/v1alpha1/Api/UpdateDomain": "autoconfig",
    "transactional_email/v1alpha1/Api/UpdateOfferSubscription": "project_id name",
    "transactional_email/v1alpha1/Api/UpdateProjectSettings": "periodic_report",
}
