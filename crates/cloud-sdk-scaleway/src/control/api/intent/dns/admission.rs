//! C59 source decisions. Validate the namespace as well as the operation.
use super::*;

pub(super) fn operation<'a>(s: Subject<'_>, spec: &'a Spec) -> Result<(bool, &'a str)> {
    if spec.owner != 59
        || spec.service.as_str() != "domain"
        || spec.version != ApiVersion::V2Beta1
        || spec.experimental
        || s.destination.service() != spec.service
        || s.destination.locality() != Locality::Global
        || !spec.locations.admits(Locality::Global)
    {
        return Err(ContractError::Route);
    }
    let (api, name) = spec
        .key
        .strip_prefix("domain/v2beta1/")
        .and_then(|v| v.split_once('/'))
        .ok_or(ContractError::Route)?;
    let template = match (api, name) {
        ("Api", "ClearDNSZoneRecords") => "/dns-zones/{dns_zone}/records",
        ("Api", "CloneDNSZone") => "/dns-zones/{dns_zone}/clone",
        ("Api", "CreateDNSZone") => "/dns-zones",
        ("Api", "CreateSSLCertificate") => "/ssl-certificates",
        ("Api", "DeleteDNSZone") => "/dns-zones/{dns_zone}",
        ("Api", "DeleteDNSZoneTsigKey") => "/dns-zones/{dns_zone}/tsig-key",
        ("Api", "DeleteSSLCertificate") => "/ssl-certificates/{dns_zone}",
        ("Api", "ExportRawDNSZone") => "/dns-zones/{dns_zone}/raw",
        ("Api", "GetDNSZoneTsigKey") => "/dns-zones/{dns_zone}/tsig-key",
        ("Api", "GetDNSZoneVersionDiff") => "/dns-zones/version/{dns_zone_version_id}/diff",
        ("Api", "GetSSLCertificate") => "/ssl-certificates/{dns_zone}",
        ("Api", "ImportProviderDNSZone") => "/dns-zones/{dns_zone}/import-provider",
        ("Api", "ImportRawDNSZone") => "/dns-zones/{dns_zone}/raw",
        ("Api", "ListDNSZoneNameservers") => "/dns-zones/{dns_zone}/nameservers",
        ("Api", "ListDNSZoneRecords") => "/dns-zones/{dns_zone}/records",
        ("Api", "ListDNSZoneVersionRecords") => "/dns-zones/version/{dns_zone_version_id}",
        ("Api", "ListDNSZoneVersions") => "/dns-zones/{dns_zone}/versions",
        ("Api", "ListDNSZones") => "/dns-zones",
        ("Api", "ListSSLCertificates") => "/ssl-certificates",
        ("Api", "RefreshDNSZone") => "/dns-zones/{dns_zone}/refresh",
        ("Api", "RestoreDNSZoneVersion") => "/dns-zones/version/{dns_zone_version_id}/restore",
        ("Api", "UpdateDNSZone") => "/dns-zones/{dns_zone}",
        ("Api", "UpdateDNSZoneNameservers") => "/dns-zones/{dns_zone}/nameservers",
        ("Api", "UpdateDNSZoneRecords") => "/dns-zones/{dns_zone}/records",
        ("RegistrarApi", "BuyDomains") => "/buy-domains",
        ("RegistrarApi", "CheckContactsCompatibility") => "/check-contacts-compatibility",
        ("RegistrarApi", "CreateContact") => "/contacts",
        ("RegistrarApi", "CreateDomainHost") => "/domains/{domain}/hosts",
        ("RegistrarApi", "DeleteDomainHost") => "/domains/{domain}/hosts/{name}",
        ("RegistrarApi", "DeleteExternalDomain") => "/external-domains/{domain}",
        ("RegistrarApi", "DisableDomainAutoRenew") => "/domains/{domain}/disable-auto-renew",
        ("RegistrarApi", "DisableDomainDNSSEC") => "/domains/{domain}/disable-dnssec",
        ("RegistrarApi", "EnableDomainAutoRenew") => "/domains/{domain}/enable-auto-renew",
        ("RegistrarApi", "EnableDomainDNSSEC") => "/domains/{domain}/enable-dnssec",
        ("RegistrarApi", "GetContact") => "/contacts/{contact_id}",
        ("RegistrarApi", "GetDomain") => "/domains/{domain}",
        ("RegistrarApi", "GetDomainAuthCode") => "/domains/{domain}/auth-code",
        ("RegistrarApi", "ListContacts") => "/contacts",
        ("RegistrarApi", "ListDomainHosts") => "/domains/{domain}/hosts",
        ("RegistrarApi", "ListDomains") => "/domains",
        ("RegistrarApi", "ListInboundTransfers") => "/inbound-transfers",
        ("RegistrarApi", "ListRenewableDomains") => "/renewable-domains",
        ("RegistrarApi", "ListTasks") => "/tasks",
        ("RegistrarApi", "ListTlds") => "/tlds",
        ("RegistrarApi", "LockDomainTransfer") => "/domains/{domain}/lock-transfer",
        ("RegistrarApi", "RegisterExternalDomain") => "/external-domains",
        ("RegistrarApi", "RenewDomains") => "/renew-domains",
        ("RegistrarApi", "RetryInboundTransfer") => "/retry-inbound-transfer",
        ("RegistrarApi", "SearchAvailableDomains") => "/search-domains",
        ("RegistrarApi", "TradeDomain") => "/domains/{domain}/trade",
        ("RegistrarApi", "TransferInDomain") => "/domains/transfer-domains",
        ("RegistrarApi", "UnlockDomainTransfer") => "/domains/{domain}/unlock-transfer",
        ("RegistrarApi", "UpdateContact") => "/contacts/{contact_id}",
        ("RegistrarApi", "UpdateDomain") => "/domains/{domain}",
        ("RegistrarApi", "UpdateDomainHost") => "/domains/{domain}/hosts/{name}",
        _ => return Err(ContractError::Route),
    };
    if spec.template.strip_prefix("/domain/v2beta1") != Some(template) {
        return Err(ContractError::Route);
    }
    wire(spec, name)?;
    Ok((api == "RegistrarApi", name))
}

fn wire(spec: &Spec, name: &str) -> Result<()> {
    let (method, risk, sensitive, precondition) = match name {
        "ClearDNSZoneRecords"
        | "DeleteDNSZone"
        | "DeleteDNSZoneTsigKey"
        | "DeleteSSLCertificate"
        | "DeleteDomainHost"
        | "DeleteExternalDomain" => (Method::Delete, Risk::Destructive, false, true),
        "CloneDNSZone" | "CreateDNSZone" | "CreateDomainHost" => {
            (Method::Post, Risk::Mutation, false, false)
        }
        "CreateSSLCertificate"
        | "EnableDomainDNSSEC"
        | "LockDomainTransfer"
        | "RegisterExternalDomain"
        | "UnlockDomainTransfer" => (Method::Post, Risk::Mutation, true, true),
        "ExportRawDNSZone"
        | "GetDNSZoneTsigKey"
        | "GetDNSZoneVersionDiff"
        | "GetSSLCertificate"
        | "ListDNSZoneRecords"
        | "ListDNSZoneVersionRecords"
        | "ListSSLCertificates"
        | "GetContact"
        | "GetDomain"
        | "GetDomainAuthCode"
        | "ListContacts"
        | "ListDomains"
        | "ListInboundTransfers"
        | "ListRenewableDomains"
        | "ListTasks" => (Method::Get, Risk::Read, true, false),
        "ImportProviderDNSZone" | "ImportRawDNSZone" | "DisableDomainDNSSEC" => {
            (Method::Post, Risk::Destructive, true, true)
        }
        "ListDNSZoneNameservers"
        | "ListDNSZoneVersions"
        | "ListDNSZones"
        | "ListDomainHosts"
        | "ListTlds"
        | "SearchAvailableDomains" => (Method::Get, Risk::Read, false, false),
        "RefreshDNSZone" => (Method::Post, Risk::Mutation, false, true),
        "RestoreDNSZoneVersion" => (Method::Post, Risk::Destructive, false, true),
        "UpdateDNSZone" => (Method::Patch, Risk::Mutation, false, true),
        "UpdateDNSZoneNameservers" => (Method::Put, Risk::Destructive, false, true),
        "UpdateDNSZoneRecords" | "UpdateDomain" => (Method::Patch, Risk::Destructive, true, true),
        "BuyDomains" | "EnableDomainAutoRenew" => {
            (Method::Post, Risk::BillableMutation, true, true)
        }
        "CheckContactsCompatibility" | "CreateContact" => {
            (Method::Post, Risk::Mutation, true, false)
        }
        "DisableDomainAutoRenew" | "RetryInboundTransfer" | "TradeDomain" | "TransferInDomain" => {
            (Method::Post, Risk::BillableDestructive, true, true)
        }
        "RenewDomains" => (Method::Post, Risk::BillableMutation, false, true),
        "UpdateContact" => (Method::Patch, Risk::Mutation, true, true),
        "UpdateDomainHost" => (Method::Patch, Risk::Destructive, false, true),
        _ => return Err(ContractError::Route),
    };
    let pages = match name {
        "ListDNSZoneRecords" => Some("records"),
        "ListDNSZoneVersionRecords" => Some("records"),
        "ListDNSZoneVersions" => Some("versions"),
        "ListDNSZones" => Some("dns_zones"),
        "ListSSLCertificates" => Some("certificates"),
        "ListContacts" => Some("contacts"),
        "ListDomainHosts" => Some("hosts"),
        "ListDomains" => Some("domains"),
        "ListInboundTransfers" => Some("inbound_transfers"),
        "ListRenewableDomains" => Some("domains"),
        "ListTasks" => Some("tasks"),
        "ListTlds" => Some("tlds"),
        _ => None,
    };
    let body = if method == Method::Get || method == Method::Delete {
        schema::Body::None
    } else {
        schema::Body::Json
    };
    if method != spec.method
        || spec.risk != risk
        || spec.sensitive_read != sensitive
        || spec.precondition != precondition
        || spec.pages.map(|page| page.name) != pages
        || spec.pages.is_some_and(|p| {
            p.maximum != 100
                || p.style != schema::Paging::PageSize
                || p.kind != schema::Collection::Array
                || !matches!(p.total, schema::Total::Body)
        })
        || spec.body != body
        || !matches!(
            (name == "DeleteDNSZoneTsigKey", spec.reply),
            (true, schema::Reply::Empty204) | (false, schema::Reply::Json200)
        )
    {
        return Err(ContractError::Route);
    }
    Ok(())
}
