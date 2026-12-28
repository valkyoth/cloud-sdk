"""C64: explicit tenant, recipient, privileges, retention and exposure."""

REQUIRED = {
    "cockpit/v1/GlobalApi/SyncGrafanaDataSources": "project_id",
    "cockpit/v1/GlobalApi/CreateGrafanaUser": "project_id role",
    "cockpit/v1/GlobalApi/ResetGrafanaUserPassword": "project_id",
    "cockpit/v1/GlobalApi/SelectPlan": "project_id plan_name",
    "cockpit/v1/RegionalApi/CreateContactPoint": "email send_resolved_notifications",
    "cockpit/v1/RegionalApi/UpdateContactPoint": "email send_resolved_notifications",
    "cockpit/v1/RegionalApi/DeleteContactPoint": "email",
    # Empty means all, not none. Require a deliberate selection even then.
    "cockpit/v1/RegionalApi/EnableAlertRules": "rule_ids",
    "cockpit/v1/RegionalApi/DisableAlertRules": "rule_ids",
    "cockpit/v1/RegionalApi/CreateDataSource": "retention_days",
    "cockpit/v1/RegionalApi/CreateToken": "token_scopes",
    "dataviz/v1alpha1/Api/CreateEndpoint": "endpoint_spec",
    "dataviz/v1alpha1/Api/UpdateUser": "password",
}
