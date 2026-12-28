//! Registrar actions are distinct from DNS-zone changes. No change of owner,
//! recurring charge, unlock or transfer is inferred from a related action.
use super::*;

fn filter(s: Subject<'_>, key: &str, check: fn(&str) -> Result<()>) -> Result<()> {
    if let Some(value) = s.query(key) {
        check(value.text()?)?;
    }
    Ok(())
}

fn repeated(s: Subject<'_>, key: &str, max: usize, check: fn(&str) -> Result<()>) -> Result<()> {
    if let Some(values) = s.query(key) {
        distinct(Fields::array(values)?, max, check)?;
    }
    Ok(())
}

fn list(s: Subject<'_>, op: &str) -> Result<()> {
    filtered(s)?;
    filter(s, "domain", names::domain)?;
    match op {
        "ListContacts" => {
            filter(s, "email", contacts::email)?;
            filter(s, "search", label)?;
            repeated(s, "compatibility_domains", 100, names::domain)?;
            if s.query("compatibility_role").is_some() && s.query("compatibility_domains").is_none()
            {
                return Err(ContractError::Combination);
            }
            for key in ["compatibility_role", "role"] {
                if let Some(role) = s.query(key)
                    && role.text()? == "unknown_role"
                {
                    return Err(ContractError::Value);
                }
            }
        }
        "ListTasks" => {
            repeated(s, "types", 64, label)?;
            repeated(s, "statuses", 16, label)?;
        }
        "ListDomains" => filter(s, "registrar", label)?,
        "ListInboundTransfers" | "ListRenewableDomains" => (),
        _ => return Err(ContractError::Route),
    }
    Ok(())
}

fn host(s: Subject<'_>, spec: &Spec, op: &str) -> Result<()> {
    let change = match op {
        "CreateDomainHost" => DnsChange::CreateHost,
        "UpdateDomainHost" => DnsChange::UpdateHost,
        "DeleteDomainHost" => DnsChange::DeleteHost,
        _ => return Err(ContractError::Route),
    };
    let r = review::require(s, spec, change)?;
    let DnsEvidence::Domain {
        domain,
        external: false,
        ..
    } = r.evidence
    else {
        return Err(ContractError::Intent);
    };
    let name = s.get("name").ok_or(ContractError::Missing)?.text()?;
    names::domain(name)?;
    if domain != path(s, "domain")? || !names::child(name, domain) {
        return Err(ContractError::Scope);
    }
    if op != "DeleteDomainHost" {
        names::ips(Fields(s.fields).list("ips")?)?;
    }
    Ok(())
}

fn transition(s: Subject<'_>, spec: &Spec, op: &str) -> Result<()> {
    let c = match op {
        "EnableDomainAutoRenew" => DnsChange::AutoRenew,
        "DisableDomainAutoRenew" => DnsChange::StopRenewal,
        "LockDomainTransfer" => DnsChange::Lock,
        "UnlockDomainTransfer" => DnsChange::Unlock,
        "GetDomainAuthCode" => DnsChange::ReadSecret,
        "DeleteExternalDomain" => DnsChange::RemoveExternal,
        "UpdateDomain" => DnsChange::AssignContacts,
        _ => return Err(ContractError::Route),
    };
    let review = review::require(s, spec, c)?;
    let DnsEvidence::Domain {
        domain,
        external,
        auto_renew,
        transfer_locked,
        ..
    } = review.evidence
    else {
        return Err(ContractError::Intent);
    };
    if domain != path(s, "domain")? {
        return Err(ContractError::Scope);
    }
    consent(external == (c == DnsChange::RemoveExternal))?;
    match c {
        DnsChange::Lock | DnsChange::ReadSecret => consent(!transfer_locked),
        DnsChange::Unlock => consent(transfer_locked),
        DnsChange::AutoRenew => consent(!auto_renew && review.recurring),
        DnsChange::StopRenewal => consent(auto_renew),
        DnsChange::RemoveExternal => consent(review.change_ds),
        DnsChange::AssignContacts => {
            // Deprecated owner fields are not a substitute for TradeDomain.
            let fields = Fields(s.fields);
            if fields.has("owner_contact") || fields.has("owner_contact_id") {
                return Err(ContractError::Combination);
            }
            if contacts::roles(fields, review)? == 0 {
                return Err(ContractError::Missing);
            }
            Ok(())
        }
        _ => Err(ContractError::Route),
    }
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, op: &str) -> Result<()> {
    let f = Fields(s.fields);
    match op {
        "GetContact" | "GetDomain" | "ListDomainHosts" => Ok(()),
        "ListTlds" => repeated(s, "tlds", 100, names::tld),
        "SearchAvailableDomains" => {
            let domains = s.query("domains").ok_or(ContractError::Missing)?;
            distinct(Fields::array(domains)?, 10, names::search)?;
            repeated(s, "tlds", 100, names::tld)
        }
        "ListContacts"
        | "ListTasks"
        | "ListDomains"
        | "ListInboundTransfers"
        | "ListRenewableDomains" => list(s, op),
        "GetDomainAuthCode"
        | "EnableDomainAutoRenew"
        | "DisableDomainAutoRenew"
        | "LockDomainTransfer"
        | "UnlockDomainTransfer"
        | "DeleteExternalDomain"
        | "UpdateDomain" => transition(s, spec, op),
        "EnableDomainDNSSEC" | "DisableDomainDNSSEC" => {
            delegation::dnssec(s, spec, op == "EnableDomainDNSSEC")
        }
        "RegisterExternalDomain" => {
            review::require(s, spec, DnsChange::Register)?;
            names::domain(f.text("domain")?)
        }
        "CheckContactsCompatibility" => {
            contacts::compatibility(f, review::require(s, spec, DnsChange::CheckContacts)?)
        }
        "CreateContact" => {
            contacts::input(f, review::require(s, spec, DnsChange::CreateContact)?, true)
        }
        "UpdateContact" => contacts::input(
            f,
            review::require(s, spec, DnsChange::UpdateContact)?,
            false,
        ),
        "CreateDomainHost" | "DeleteDomainHost" | "UpdateDomainHost" => host(s, spec, op),
        "BuyDomains" => orders::registration(s, spec),
        "RenewDomains" => orders::renewal(s, spec),
        "TradeDomain" => orders::trade(s, spec),
        "TransferInDomain" => orders::transfer(s, spec),
        "RetryInboundTransfer" => orders::retry(s, spec),
        _ => Err(ContractError::Route),
    }
}
