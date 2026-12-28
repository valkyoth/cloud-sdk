use super::*;

pub(super) fn directory(value: &str, owner: &str) -> Result<()> {
    label(value, 1024)?;
    let relative = if value.starts_with('/') {
        value
            .strip_prefix("/home/")
            .and_then(|path| path.strip_prefix(owner))
            .and_then(|path| path.strip_prefix('/'))
            .ok_or(ContractError::Scope)?
    } else {
        value
    };
    for part in relative.split('/') {
        identifier(part)?;
    }
    Ok(())
}

pub(super) fn associated(v: &HostingReview<'_>, target: HostingDomain<'_>) -> Result<()> {
    domain(target.name)?;
    let plan = v.plan()?;
    if let Some((source, site)) = target.website {
        if plans::is_main(plan, target.name)?
            || source.operation != site::ListWebsites::ID
            || source.id != v.id
            || source.user != v.user
            || source.region != v.region
            || source.account != v.account
            || !matches!(decision(source)?, Service::List)
        {
            return Err(ContractError::Scope);
        }
        return expect(site.get(site::Website::DOMAIN)?, target.name);
    }
    let info = plan.get(api::Hosting::DOMAIN_INFO)?.required()?;
    if let Presence::Value(sub) = info.get(api::HostingDomain::SUBDOMAIN)?
        && sub.inspect(|sub| sub == target.name)?
    {
        return Ok(());
    }
    let custom = info.get(api::HostingDomain::CUSTOM_DOMAIN)?.required()?;
    expect(
        custom.get(api::HostingDomainCustomDomain::DOMAIN)?,
        target.name,
    )?;
    expect(
        custom.get(api::HostingDomainCustomDomain::DOMAIN_STATUS)?,
        "valid",
    )
}

pub(super) fn request(
    s: Subject<'_>,
    op: &str,
    v: &HostingReview<'_>,
    action: Service<'_>,
) -> Result<()> {
    match (op, action) {
        (site::ListWebsites::ID, Service::List) => Ok(()),
        (site::CreateWebsite::ID, Service::CreateWebsite(zone)) => {
            confirm(required(s, "domain_name")? == zone.name)?;
            domains::ownership(v, zone)
        }
        (site::ResetWebsite::ID | site::DeleteWebsite::ID, Service::Wipe(target)) => {
            v.unprotected()?;
            confirm(
                target.backup_verified
                    && target.mail_accounts == 0
                    && target.ftp_accounts == 0
                    && target.other_consumers == 0,
            )?;
            confirm(v.id == Some(target.hosting) && required(s, "domain_name")? == target.name)?;
            domain(target.name)?;
            directory(target.path, v.user.ok_or(ContractError::Intent)?)?;
            expect(target.website.get(site::Website::DOMAIN)?, target.name)?;
            expect(target.website.get(site::Website::PATH)?, target.path)?;
            if op == site::DeleteWebsite::ID {
                let plan = v.plan()?;
                let info = plan.get(api::Hosting::DOMAIN_INFO)?.required()?;
                confirm(!plans::is_main(plan, target.name)?)?;
                // Older responses supply just the free prefix. A directory
                // with this label is not evidence that the site is secondary.
                if let Presence::Value(sub) = info.get(api::HostingDomain::SUBDOMAIN)? {
                    confirm(sub.inspect(|v| target.name.split('.').next() != Some(v))?)?;
                }
            }
            Ok(())
        }
        _ => Err(ContractError::Intent),
    }
}

fn website(data: &Value, owner: &str) -> Result<()> {
    data.required("domain")?.with_text(domain)??;
    data.required("path")?
        .with_text(|path| directory(path, owner))??;
    data.required("ssl_status")?.boolean()?;
    Ok(())
}

pub(super) fn response(
    op: &str,
    v: &HostingReview<'_>,
    action: Service<'_>,
    data: &Value,
) -> Result<()> {
    let owner = v.user.ok_or(ContractError::Intent)?;
    match (op, action) {
        (site::ListWebsites::ID, Service::List) => {
            let sites = data.required("websites")?.array()?;
            unique(sites, "domain", 100)?;
            for item in sites {
                website(item, owner)?;
            }
            Ok(())
        }
        (site::CreateWebsite::ID, Service::CreateWebsite(zone)) => {
            website(data, owner)?;
            equal(data.required("domain")?, zone.name)
        }
        (site::ResetWebsite::ID, Service::Wipe(target)) => {
            website(data, owner)?;
            equal(data.required("domain")?, target.name)?;
            equal(data.required("path")?, target.path)
        }
        // Only a bodyless 204 can succeed for deletion.
        _ => Err(ContractError::Route),
    }
}
