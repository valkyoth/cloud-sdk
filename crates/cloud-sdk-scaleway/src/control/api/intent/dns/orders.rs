//! Orders bind the complete domain set and a separate, exact cost decision.
use super::*;

fn owner(f: Fields<'_>) -> bool {
    f.has("owner_contact_id") || f.has("owner_contact") || f.has("owner_contact_update")
}

pub(super) fn registration(s: Subject<'_>, spec: &Spec) -> Result<()> {
    let f = Fields(s.fields);
    distinct(f.list("domains")?, 100, names::domain)?;
    let reviewed = review::require(s, spec, DnsChange::Buy)?;
    if f.boolean("auto_renew")? == Some(true) {
        consent(reviewed.recurring)?;
    }
    if !owner(f) {
        return Err(ContractError::Missing);
    }
    contacts::roles(f, reviewed)?;
    Ok(())
}

pub(super) fn renewal(s: Subject<'_>, spec: &Spec) -> Result<()> {
    let fields = Fields(s.fields);
    distinct(fields.list("domains")?, 100, names::domain)?;
    let change = if fields.boolean("force_late_renewal")? == Some(true) {
        DnsChange::LateRenew
    } else {
        DnsChange::Renew
    };
    review::require(s, spec, change)?;
    Ok(())
}

pub(super) fn trade(s: Subject<'_>, spec: &Spec) -> Result<()> {
    let f = Fields(s.fields);
    let r = review::require(s, spec, DnsChange::Trade)?;
    let DnsEvidence::Domain {
        domain,
        external: false,
        ..
    } = r.evidence
    else {
        return Err(ContractError::Intent);
    };
    if domain != path(s, "domain")? {
        return Err(ContractError::Scope);
    }
    // Never let an implicit account contact select the new registrant.
    if f.one(&["new_owner_contact_id", "new_owner_contact"])? == "new_owner_contact_id" {
        uuid(f.text("new_owner_contact_id")?)
    } else {
        contacts::input(f.child("new_owner_contact")?, r, true)
    }
}

pub(super) fn transfer(s: Subject<'_>, spec: &Spec) -> Result<()> {
    let f = Fields(s.fields);
    let domains = f.list("domains")?;
    nonempty(domains.len(), 100)?;
    let r = review::require(s, spec, DnsChange::Transfer)?;
    contacts::roles(f, r)?;
    for (i, item) in domains.iter().enumerate() {
        let transfer = Fields::object(item)?;
        let offer = r.offers.get(i).ok_or(ContractError::Intent)?;
        if let Some(code) = transfer.optional("auth_code")? {
            handoff::secret(code)?;
        } else {
            consent(offer.no_code)?;
        }
        consent(owner(f) || offer.no_contact)?;
    }
    Ok(())
}

pub(super) fn retry(s: Subject<'_>, spec: &Spec) -> Result<()> {
    let f = Fields(s.fields);
    let r = review::require(s, spec, DnsChange::Retry)?;
    let DnsEvidence::FailedTransfer { domain, status, .. } = r.evidence else {
        return Err(ContractError::Intent);
    };
    if domain != f.text("domain")? {
        return Err(ContractError::Scope);
    }
    // Do not turn pending, already transferring, completed, rate-limited
    // or unknown status into an automatic or duplicate order.
    consent(matches!(
        status,
        "err_internal"
            | "err_transfer_prohibited"
            | "err_transfer_impossible"
            | "err_invalid_authcode"
            | "err_domain_too_young"
    ))?;
    if let Some(code) = f.optional("auth_code")? {
        handoff::secret(code)?;
    } else if status == "err_invalid_authcode" {
        return Err(ContractError::Missing);
    }
    Ok(())
}

pub(super) fn observed(s: Subject<'_>, v: &Value) -> Result<()> {
    ownership(s, v, true)?;
    checked(v.required("task_id")?, uuid)?;
    let expected = review::current(s)?;
    let domains = v.required("domains")?.array()?;
    if domains.len() != expected.offers.len() {
        return Err(ContractError::Scope);
    }
    for item in domains {
        checked(item, names::domain)?;
    }
    // OrderResponse lists the ordered domains but need not preserve request
    // order. Input duplicates are forbidden, so require a bijection.
    for offer in expected.offers {
        if !domains
            .iter()
            .any(|value| equal(value, offer.domain).is_ok())
        {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}
