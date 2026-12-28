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
    # Database linking and DNS selection are runtime alternatives.
    "webhosting/v1/DatabaseApi/CreateDatabase": "database_name",
    "webhosting/v1/DatabaseApi/CreateDatabaseUser": "username password",
    "webhosting/v1/DatabaseApi/AssignDatabaseUser": "username",
    "webhosting/v1/DatabaseApi/UnassignDatabaseUser": "username",
    "webhosting/v1/DatabaseApi/ChangeDatabaseUserPassword": "password",
    "webhosting/v1/DnsApi/CheckUserOwnsDomain": "project_id",
    "webhosting/v1/FreeDomainApi/CheckFreeDomainAvailability": "slug root_domain",
    "webhosting/v1/FtpAccountApi/CreateFtpAccount": "username path password",
    "webhosting/v1/FtpAccountApi/ChangeFtpAccountPassword": "password",
    "webhosting/v1/MailAccountApi/CreateMailAccount": "domain username password",
    "webhosting/v1/MailAccountApi/ChangeMailAccountPassword": "domain username password",
    "webhosting/v1/MailAccountApi/RemoveMailAccount": "domain username",
    "webhosting/v1/WebsiteApi/CreateWebsite": "domain_name",
}
