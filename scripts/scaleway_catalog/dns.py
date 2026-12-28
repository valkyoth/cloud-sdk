"""C59 local DNS decisions, additive to the schema and SDK requirements."""

# Bind destination projects and make overwrite, publication, recreation,
# auto-renewal and the late-renewal surcharge decisions explicit. Contact,
# import-source, identifier and DS alternatives are value dependent.
REQUIRED: dict[str, str] = {
    "domain/v2beta1/Api/CloneDNSZone": "overwrite project_id",
    "domain/v2beta1/Api/ImportProviderDNSZone": "online_v1",
    "domain/v2beta1/Api/ImportRawDNSZone": "project_id",
    "domain/v2beta1/Api/RefreshDNSZone": "recreate_dns_zone recreate_sub_dns_zone",
    "domain/v2beta1/Api/UpdateDNSZoneRecords": "disallow_new_zone_creation",
    "domain/v2beta1/RegistrarApi/BuyDomains": "project_id auto_renew",
    "domain/v2beta1/RegistrarApi/CreateContact": "project_id legal_form resale whois_opt_in",
    "domain/v2beta1/RegistrarApi/CreateDomainHost": "ips",
    "domain/v2beta1/RegistrarApi/RegisterExternalDomain": "project_id",
    "domain/v2beta1/RegistrarApi/RenewDomains": "force_late_renewal",
    "domain/v2beta1/RegistrarApi/RetryInboundTransfer": "project_id",
    "domain/v2beta1/RegistrarApi/TransferInDomain": "project_id",
    "domain/v2beta1/RegistrarApi/UpdateDomainHost": "ips",
}
