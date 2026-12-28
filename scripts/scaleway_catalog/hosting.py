"""Reviewed Web Hosting operands. Check conditional domain and update groups at runtime."""

REQUIRED = {
    # The contact can receive the first login. Never infer it or a project.
    "webhosting/v1/HostingApi/CreateHosting": "offer_id project_id email",
    "webhosting/v1/HostingApi/AddCustomDomain": "domain_name",
    "webhosting/v1/HostingApi/RemoveCustomDomain": "domain_name",
    "webhosting/v1/HostingApi/DeleteHostingDomains": "domains",
    "webhosting/v1/HostingApi/UpdateHostingFreeDomain": "free_domain",
    "webhosting/v1/HostingApi/MigrateControlPanel": "control_panel_name offer_id",
    "webhosting/v1/BackupApi/RestoreBackupItems": "item_ids",
}
