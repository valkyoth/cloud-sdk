use super::*;
use api::{Hosting as H, HostingDomain as Domain, HostingDomainCustomDomain as Custom};

pub(super) fn check(s: Subject<'_>, op: &str, v: &HostingReview<'_>) -> Result<()> {
    match (op, v.change) {
        (api::GetHosting::ID | api::GetResourceSummary::ID, Change::Observe) => Ok(()),
        (offers::ListOffers::ID, Change::Observe) => {
            selection(s, "control_panels", None, panel_name)
        }
        (api::ListHostings::ID, Change::Observe) => {
            selection(s, "control_panels", None, panel_name)?;
            selection(s, "tags", None, tag)?;
            selection(s, "statuses", None, |value| {
                confirm(value != "unknown_status")
            })?;
            if let Some(value) = s.query("domain") {
                domain(value.text()?)?;
            }
            if let Some(value) = s.query("subdomain") {
                slug(value.text()?)?;
            }
            Ok(())
        }
        (api::CreateHosting::ID, Change::Order(order)) => create(s, order),
        (api::UpdateHosting::ID, Change::Update(edit)) => update(s, v, edit),
        (api::ResetHostingPassword::ID, Change::ResetPassword) => Ok(()),
        (api::CreateSession::ID, Change::Session(origin)) => panel::approve(v.plan()?, origin),
        (api::DeleteHosting::ID, Change::Delete(target)) => {
            v.unprotected()?;
            confirm(!matches!(v.plan()?.get(H::COMMITMENT)?, Presence::Value(_)))?;
            primary(v.plan()?, target)
        }
        (api::ResetHosting::ID, Change::Reset(target)) => {
            v.unprotected()?;
            primary(v.plan()?, target)
        }
        (api::MigrateControlPanel::ID, Change::Migrate(offer)) => {
            v.unprotected()?;
            confirm(
                required(s, "control_panel_name")? == offer.panel
                    && required(s, "offer_id")? == offer.id,
            )?;
            catalog::approve(s, offer)
        }
        (api::AddCustomDomain::ID, Change::Attach(name)) => {
            domain(name)?;
            confirm(required(s, "domain_name")? == name)?;
            let info = v.plan()?.get(H::DOMAIN_INFO)?.required()?;
            confirm(!matches!(
                info.get(Domain::CUSTOM_DOMAIN)?,
                Presence::Value(_)
            ))?;
            if let Presence::Value(sub) = info.get(Domain::SUBDOMAIN)? {
                confirm(sub.inspect(|v| v != name)?)?;
            }
            Ok(())
        }
        (api::RemoveCustomDomain::ID, Change::Detach(name)) => {
            v.unprotected()?;
            domain(name)?;
            confirm(required(s, "domain_name")? == name)?;
            let info = v.plan()?.get(H::DOMAIN_INFO)?.required()?;
            let alias = info.get(Domain::CUSTOM_DOMAIN)?.required()?;
            expect(alias.get(Custom::DOMAIN)?, name)
        }
        (api::DeleteHostingDomains::ID, Change::DeleteDomains(names)) => {
            v.unprotected()?;
            selection(s, "domains", Some(names), domain)?;
            for name in names {
                require_secondary(v.plan()?, name)?;
            }
            confirm(!names.is_empty())
        }
        (api::UpdateHostingFreeDomain::ID, Change::FreeDomain(name)) => {
            v.unprotected()?;
            free_domain(name)?;
            confirm(required(s, "free_domain")? == name)?;
            let info = v.plan()?.get(H::DOMAIN_INFO)?.required()?;
            confirm(
                info.get(Domain::SUBDOMAIN)?
                    .required()?
                    .inspect(|v| v != name)?,
            )
        }
        _ => Err(ContractError::Intent),
    }
}

fn primary(plan: &View<'_, H>, target: &str) -> Result<()> {
    free_domain(target)?;
    confirm(is_main(plan, target)?)
}

pub(super) fn is_main(plan: &View<'_, H>, target: &str) -> Result<bool> {
    if let Presence::Value(info) = plan.get(H::DOMAIN_INFO)? {
        if let Presence::Value(custom) = info.get(Domain::CUSTOM_DOMAIN)?
            && custom
                .get(Custom::DOMAIN)?
                .required()?
                .inspect(|v| v == target)?
        {
            return Ok(true);
        }
        if let Presence::Value(sub) = info.get(Domain::SUBDOMAIN)?
            && sub.inspect(|v| v == target)?
        {
            return Ok(true);
        }
    }
    Ok(matches!(plan.get(H::DOMAIN)?,Presence::Value(value) if value.inspect(|v|v==target)?))
}

// A legacy prefix can veto deletion, but never proves an exact primary identity.
pub(super) fn require_secondary(plan: &View<'_, H>, target: &str) -> Result<()> {
    confirm(!is_main(plan, target)?)?;
    let label = target.split('.').next().ok_or(ContractError::Value)?;
    if let Presence::Value(old) = plan.get(H::DOMAIN)? {
        confirm(old.inspect(|v| v != label)?)?;
    }
    if let Presence::Value(info) = plan.get(H::DOMAIN_INFO)?
        && let Presence::Value(sub) = info.get(Domain::SUBDOMAIN)?
    {
        confirm(sub.inspect(|v| v != label)?)?;
    }
    Ok(())
}

pub(super) fn free_domain(value: &str) -> Result<()> {
    if value.contains('.') {
        domain(value)
    } else {
        slug(value)
    }
}

fn create(s: Subject<'_>, o: &HostingOrder<'_>) -> Result<()> {
    email(o.email)?;
    confirm(required(s, "email")? == o.email && required(s, "offer_id")? == o.offer.id)?;
    confirm(s.get("domain").map(Part::text).transpose()? == o.domain)?;
    confirm(s.get("subdomain").map(Part::text).transpose()? == o.subdomain)?;
    if o.domain.is_none() && o.subdomain.is_none() {
        return Err(ContractError::Missing);
    }
    if let Some(d) = o.domain {
        domain(d)?;
    }
    if let Some(prefix) = o.subdomain {
        slug(prefix)?;
    }
    confirm(flag(s, "skip_welcome_email")?.unwrap_or(false) != o.welcome)?;
    selection(s, "tags", Some(o.tags), tag)?;
    if let Some(lang) = s.get("language") {
        confirm(lang.text()? != "unknown_language_code")?;
    }
    if o.domain.is_none() {
        confirm(
            o.dns == HostingDns::Manual
                && s.get("domain_configuration").is_none()
                && s.get("auto_config_domain_dns").is_none(),
        )?;
    }
    confirm(dns(s)? == o.dns)?;
    catalog::approve(s, o.offer)
}

pub(super) fn dns(s: Subject<'_>) -> Result<HostingDns> {
    let (obj, keys) = match (
        s.get("domain_configuration"),
        s.get("auto_config_domain_dns"),
    ) {
        (None, None) => return Ok(HostingDns::Manual),
        (Some(obj), None) => (
            obj,
            [
                "update_nameservers",
                "update_web_record",
                "update_mail_record",
                "update_all_records",
            ],
        ),
        (None, Some(obj)) => (
            obj,
            ["nameservers", "web_records", "mail_records", "all_records"],
        ),
        _ => return Err(ContractError::Combination),
    };
    let child = object(s, obj)?;
    if child.fields.is_empty() {
        return Err(ContractError::Missing);
    }
    let [ns, web, mail, all] = keys;
    let enabled = |key| -> Result<bool> { Ok(flag(child, key)?.unwrap_or(false)) };
    dns_flags(
        enabled(ns)?,
        enabled(web)?,
        enabled(mail)?,
        enabled(all)?,
        enabled("none")?,
    )
}

pub(super) fn dns_flags(
    nameservers: bool,
    web: bool,
    mail: bool,
    all: bool,
    none: bool,
) -> Result<HostingDns> {
    let parts = nameservers || web || mail;
    match (parts, all, none) {
        (false, false, _) => Ok(HostingDns::Manual),
        (true, false, false) => Ok(HostingDns::Selected {
            nameservers,
            web,
            mail,
        }),
        (false, true, false) => Ok(HostingDns::All),
        _ => Err(ContractError::Combination),
    }
}

fn update(s: Subject<'_>, v: &HostingReview<'_>, edit: &HostingUpdate<'_>) -> Result<()> {
    let n = s
        .fields
        .iter()
        .filter(|f| f.field.location == Location::Body)
        .count();
    if n == 0 {
        return Err(ContractError::Missing);
    }
    let current = v.plan()?;
    confirm(s.get("email").map(Part::text).transpose()? == edit.email)?;
    if let Some(value) = edit.email {
        email(value)?;
    }
    confirm(s.get("tags").is_some() == edit.tags.is_some())?;
    selection(s, "tags", edit.tags, tag)?;
    confirm(flag(s, "protected")? == edit.protected)?;
    if let Some(protected) = edit.protected {
        confirm(current.get(H::PROTECTED)?.required()? != protected)?;
        if !protected {
            confirm(n == 1)?;
        }
    }
    confirm(flag(s, "delete_hosting_after_commitment")? == edit.terminate.map(|t| t.1))?;
    if let Some((id, terminate)) = edit.terminate {
        if terminate {
            v.unprotected()?;
        }
        let active = current.get(H::COMMITMENT)?.required()?;
        let term = active
            .get(api::HostingCommitment::OFFER_COMMITMENT)?
            .required()?;
        expect(term.get(api::OfferCommitment::ID)?, id)?;
        confirm(
            active
                .get(api::HostingCommitment::DELETE_HOSTING_AT_END)?
                .required()?
                != terminate,
        )?;
    }
    if let Some(offer) = edit.offer {
        v.unprotected()?;
        if let Some(id) = s.get("offer_id") {
            confirm(id.text()? == offer.id)?;
        } else {
            confirm(!offer.options.is_empty())?;
            expect(
                current.get(H::OFFER)?.required()?.get(api::Offer::ID)?,
                offer.id,
            )?;
        }
        let platform = current.get(H::PLATFORM)?.required()?;
        let panel = platform.get(api::Platform::CONTROL_PANEL)?.required()?;
        expect(panel.get(api::PlatformControlPanel::NAME)?, offer.panel)?;
        catalog::approve(s, offer)?;
    } else {
        confirm(s.get("offer_id").is_none() && s.get("offer_options").is_none())?;
    }
    Ok(())
}
