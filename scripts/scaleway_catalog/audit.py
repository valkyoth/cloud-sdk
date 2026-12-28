"""Audit Trail bulk writes must never imply an omitted set or organization."""

BASE = "audit_trail/v1alpha1/Api/"
REQUIRED = {
    BASE + "CreateExportJob": "s3",
    BASE + "UpdateTrail": "cockpit",
    BASE + "CreateCustomAlertRule": "organization_id evaluation_window",
    BASE + "TestCustomAlertRule": "organization_id evaluation_window",
    "environmental_footprint/v1alpha1/UserApi/DownloadImpactReport": "type",
}
for rule, ids in (("AlertRules", "alert_rule_ids"), ("CustomAlertRules", "custom_alert_rule_ids")):
    for action in ("Enable", "Disable", "SetEnabled"):
        field = "enabled_" + ids if action == "SetEnabled" else ids
        REQUIRED[BASE + action + rule] = "organization_id " + field
