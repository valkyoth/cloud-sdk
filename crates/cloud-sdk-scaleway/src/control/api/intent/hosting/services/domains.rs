use super::*;

pub(super) fn within(name: &str, zone: &str) -> bool {
    name == zone || name.strip_suffix(zone).is_some_and(|p| p.ends_with('.'))
}

pub(super) fn ownership(v: &HostingReview<'_>, zone: HostingZone<'_>) -> Result<()> {
    let source = zone.check;
    if source.operation != dns::CheckUserOwnsDomain::ID
        || source.id.is_some()
        || source.account != v.account
        || source.region != v.region
        || !matches!(source.change, Change::Service(Service::Domain(name)) if name == zone.name)
    {
        return Err(ContractError::Scope);
    }
    domain(zone.name)?;
    domain(zone.zone)?;
    confirm(within(zone.name, zone.zone))?;
    expect(zone.domain.get(dns::Domain::NAME)?, zone.name)?;
    expect(zone.domain.get(dns::Domain::ZONE_DOMAIN_NAME)?, zone.zone)?;
    expect(zone.domain.get(dns::Domain::STATUS)?, "valid")?;
    confirm(
        zone.domain
            .get(dns::Domain::OWNER)?
            .required()?
            .inspect(|s| matches!(s, "external" | "scaleway" | "online" | "webhosting"))?,
    )?;
    confirm(
        zone.ownership
            .get(dns::CheckUserOwnsDomainResponse::OWNS_DOMAIN)?
            .required()?,
    )
}

fn availability(
    s: Subject<'_>,
    prefix: &str,
    root: &str,
    catalog: &View<'_, free::ListFreeRootDomainsResponse>,
) -> Result<()> {
    slug(prefix)?;
    domain(root)?;
    if prefix.len().checked_add(root.len()).is_none_or(|n| n > 252) {
        return Err(ContractError::Limit);
    }
    confirm(required(s, "slug")? == prefix && required(s, "root_domain")? == root)?;
    let roots = catalog
        .get(free::ListFreeRootDomainsResponse::ROOT_DOMAINS)?
        .required()?;
    for observed in roots.iter() {
        if observed?.inspect(|name| name == root)? {
            return Ok(());
        }
    }
    Err(ContractError::Scope)
}

pub(super) fn request(
    s: Subject<'_>,
    op: &str,
    v: &HostingReview<'_>,
    action: Service<'_>,
) -> Result<()> {
    match (op, action) {
        (
            free::CheckFreeDomainAvailability::ID,
            Service::Free {
                slug,
                root,
                catalog,
            },
        ) => availability(s, slug, root, catalog),
        (
            dns::GetDomain::ID | dns::SearchDomains::ID | dns::CheckUserOwnsDomain::ID,
            Service::Domain(target),
        ) => {
            let field = if op == dns::CheckUserOwnsDomain::ID {
                "domain"
            } else {
                "domain_name"
            };
            confirm(required(s, field)? == target)?;
            if op == dns::SearchDomains::ID {
                plans::free_domain(target)
            } else {
                domain(target)
            }
        }
        (dns::GetDomainDnsRecords::ID, Service::Records(target)) => {
            confirm(required(s, "domain")? == target.name)?;
            websites::associated(v, target)
        }
        (dns::SyncDomainDnsRecords::ID, Service::Sync(sync)) => {
            v.unprotected()?;
            confirm(required(s, "domain")? == sync.zone.name)?;
            websites::associated(
                v,
                HostingDomain {
                    name: sync.zone.name,
                    website: sync.website,
                },
            )?;
            ownership(v, sync.zone)?;
            records::selection(s, sync)
        }
        _ => Err(ContractError::Intent),
    }
}

fn zone(data: &Value, parent: &str) -> Result<()> {
    data.required("status")?.with_text(identifier)??;
    if let Some(choices) = data.get("available_actions")? {
        strings(choices.array()?, 16, identifier)?;
    }
    data.required("name")?.with_text(|name| -> Result<()> {
        domain(name)?;
        if let Some(zone) = data.get(parent)? {
            zone.with_text(|zone| {
                domain(zone)?;
                if !within(name, zone) {
                    return Err(ContractError::Scope);
                }
                Ok(())
            })??;
        }
        Ok(())
    })?
}

fn search(s: Subject<'_>, data: &Value) -> Result<()> {
    let rows = data.required("domains_available")?.array()?;
    unique(rows, "name", 100)?;
    let search = required(s, "domain_name")?
        .split('.')
        .next()
        .ok_or(ContractError::Missing)?;
    for item in rows {
        zone(item, "zone_name")?;
        if !item
            .required("name")?
            .with_text(|name| name.split('.').next() == Some(search))?
        {
            return Err(ContractError::Scope);
        }
        let allowed = item.required("can_create_hosting")?.boolean()?;
        if allowed
            && item
                .required("status")?
                .with_text(|v| matches!(v, "validating" | "error" | "unknown_status"))?
        {
            return Err(ContractError::Combination);
        }
        catalog::check_price(item)?;
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, op: &str, action: Service<'_>, data: &Value) -> Result<()> {
    match op {
        dns::SearchDomains::ID => search(s, data),
        dns::GetDomain::ID => {
            equal(data.required("name")?, required(s, "domain_name")?)?;
            zone(data, "zone_domain_name")?;
            data.required("owner")?.with_text(identifier)??;
            if let Some(choices) = data.get("available_dns_actions")? {
                strings(choices.array()?, 16, identifier)?;
            }
            Ok(())
        }
        dns::CheckUserOwnsDomain::ID => {
            data.required("owns_domain")?.boolean()?;
            if let Some(echo) = data.get("domain")? {
                equal(echo, required(s, "domain")?)?;
            }
            Ok(())
        }
        free::CheckFreeDomainAvailability::ID => {
            let item = data.required("free_domain")?;
            equal(item.required("slug")?, required(s, "slug")?)?;
            equal(item.required("root_domain")?, required(s, "root_domain")?)?;
            if data.required("is_available")?.boolean()?
                && let Some(reason) = data.get("reason")?
                && !reason.with_text(|v| v == "unavailable_reason_unknown")?
            {
                return Err(ContractError::Combination);
            }
            Ok(())
        }
        dns::GetDomainDnsRecords::ID | dns::SyncDomainDnsRecords::ID => {
            records::check(s, action, data)
        }
        _ => Err(ContractError::Route),
    }
}
