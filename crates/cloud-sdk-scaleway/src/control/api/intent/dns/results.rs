//! Independently validate registrar replies. Never execute an offer path,
//! trust a status to authorize a follow-up order, or publish a TXT token.
use super::*;

fn filter(s: Subject<'_>, item: &Value, key: &str) -> Result<()> {
    if let Some(expected) = s.query(key) {
        echo(item.required(key)?, expected)?;
    }
    Ok(())
}

fn domain(s: Subject<'_>, op: &str, item: &Value) -> Result<()> {
    ownership(s, item, true)?;
    let name = item.required("domain")?;
    checked(name, names::domain)?;
    zones::srn(item, "domains", name)?;
    checked(item.required("status")?, label)?;
    if let Some(expected) = s.path("domain") {
        echo(name, expected)?;
    }
    for key in ["domain", "status", "registrar"] {
        filter(s, item, key)?;
    }
    let external = item.required("is_external")?.boolean()?;
    if let Some(Part::Bool(flag)) = s.query("is_external")
        && *flag != external
    {
        return Err(ContractError::Scope);
    }
    if let Approval::Dns(r) = s.intent.approval
        && let DnsEvidence::Domain {
            external: expected, ..
        } = r.evidence
        && op != "GetDomain"
        && op != "ListDomains"
        && expected != external
    {
        return Err(ContractError::Scope);
    }
    if let Some(registration) = present(item, "external_domain_registration_status")? {
        if !external {
            return Err(ContractError::Scope);
        }
        if let Some(value) = registration.get("validation_token")? {
            checked(value, handoff::secret)?;
        }
    }
    if let Some(codes) = item.get("epp_code")? {
        let codes = codes.array()?;
        limit(codes.len(), 64)?;
        let mut locked = false;
        for code in codes {
            checked(code, label)?;
            locked |= code.with_text(|v| v == "clientTransferProhibited")?;
        }
        // An update in progress is not a promise of the eventual EPP state.
        if matches!(op, "LockDomainTransfer" | "UnlockDomainTransfer")
            && item.required("status")?.with_text(|v| v == "active")?
            && locked != (op == "LockDomainTransfer")
        {
            return Err(ContractError::Scope);
        }
    }
    if op == "ListDomains" {
        return Ok(());
    }
    if let Some(zones) = item.get("dns_zones")? {
        let list = zones.array()?;
        limit(list.len(), 256)?;
        for (i, zone) in list.iter().enumerate() {
            zones::zone(s, zone, prior(list, i)?, |_| {
                same(zone.required("domain")?, name)
            })?;
        }
    }
    let f = Fields(s.fields);
    for (field, id) in contacts::ROLES {
        if let Some(contact) = item.get(field)? {
            contacts::observed(s, contact)?;
        }
        if let Some(wanted) = f.get(id) {
            echo(item.required(field)?.required("id")?, wanted)?;
        }
        if f.has(field) {
            contacts::assigned(item.required(field)?, f.child(field)?)?;
        }
    }
    if let Some(tld) = item.get("tld")? {
        tld_info(tld, Some(name))?;
    }
    match op {
        "EnableDomainAutoRenew" | "DisableDomainAutoRenew" => {
            let enable = op == "EnableDomainAutoRenew";
            if !item.required("auto_renew_status")?.with_text(|v| {
                matches!(
                    (enable, v),
                    (true, "enabling" | "enabled") | (false, "disabling" | "disabled")
                )
            })? {
                return Err(ContractError::Scope);
            }
        }
        _ => (),
    }
    delegation::observed(s, op, item)
}

fn host(s: Subject<'_>, item: &Value) -> Result<()> {
    let domain = path(s, "domain")?;
    equal(item.required("domain")?, domain)?;
    let name = item.required("name")?;
    checked(name, names::domain)?;
    if !name.with_text(|name| names::child(name, domain))? {
        return Err(ContractError::Scope);
    }
    if let Some(expected) = s.get("name") {
        echo(name, expected)?;
    }
    checked(item.required("status")?, label)?;
    let wanted = Fields(s.fields).get("ips").map(Fields::array).transpose()?;
    names::observed_ips(item.required("ips")?.array()?, wanted)
}

fn tld_info(v: &Value, parent: Option<&Value>) -> Result<()> {
    let suffix = v.required("name")?;
    checked(suffix, names::tld)?;
    zones::srn(v, "tlds", suffix)?;
    if let Some(domain) = parent
        && !domain.with_text(|name| suffix.with_text(|tld| names::child(name, tld)))??
    {
        return Err(ContractError::Scope);
    }
    let min = v.required("duration_in_years_min")?.unsigned()?;
    let max = v.required("duration_in_years_max")?.unsigned()?;
    if min == 0 || min > max {
        return Err(ContractError::Value);
    }
    if let Some(offers) = v.get("offers")? {
        entries(offers, 64, |key, offer| {
            label(key)?;
            equal(offer.required("action")?, key)?;
            if let Some(path) = offer.get("operation_path")? {
                path.with_text(|text| bounded(text, 1024))??;
            }
            if let Some(price) = offer.get("price")?
                && (validation::signed(price.required("units")?)? < 0
                    || validation::signed(price.required("nanos")?)? < 0)
            {
                return Err(ContractError::Value);
            }
            Ok(())
        })?;
    }
    if let Some(specs) = v.get("specifications")? {
        entries(specs, 128, |key, value| {
            label(key)?;
            limit(value.with_text(str::len)?, 1024)
        })?;
    }
    Ok(())
}

fn available(s: Subject<'_>, v: &Value, exact: bool) -> Result<()> {
    let domain = v.required("domain")?;
    checked(domain, names::domain)?;
    v.required("available")?.boolean()?;
    if let Some(tld) = present(v, "tld")? {
        tld_info(tld, Some(domain))?;
    }
    if exact || matches!(s.query("strict_search"), Some(Part::Bool(true))) {
        let queries = Fields::array(s.query("domains").ok_or(ContractError::Missing)?)?;
        let suffixes = s.query("tlds").map(Fields::array).transpose()?;
        let found = domain.with_text(|answer| {
            queries.iter().any(|entry| {
                let Ok(term) = entry.text() else { return false };
                if answer == term {
                    return true;
                }
                if term.contains('.') {
                    return false;
                }
                let Some(tld) = answer.strip_prefix(term).and_then(|v| v.strip_prefix('.')) else {
                    return false;
                };
                suffixes.is_none_or(|list| list.iter().any(|value| value.text() == Ok(tld)))
            })
        })?;
        if !found {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

fn renewable(s: Subject<'_>, item: &Value) -> Result<()> {
    ownership(s, item, true)?;
    let domain = item.required("domain")?;
    checked(domain, names::domain)?;
    zones::srn(item, "domains", domain)?;
    checked(item.required("status")?, label)?;
    if let Some(years) = present(item, "renewable_duration_in_years")?
        && validation::signed(years)? < 0
    {
        return Err(ContractError::Value);
    }
    let mut previous = None;
    for key in [
        "expired_at",
        "limit_renew_at",
        "limit_redemption_at",
        "estimated_delete_at",
    ] {
        if let Some(stamp) = when(item, key)? {
            if previous.is_some_and(|earlier| earlier > stamp) {
                return Err(ContractError::Value);
            }
            previous = Some(stamp);
        }
    }
    if let Some(tld) = item.get("tld")? {
        tld_info(tld, Some(domain))?;
    }
    Ok(())
}

fn catalog(s: Subject<'_>, op: &str, v: &Value) -> Result<()> {
    let (key, id) = match op {
        "ListDomainHosts" => ("hosts", "name"),
        "ListDomains" | "ListRenewableDomains" => ("domains", "domain"),
        "ListTlds" => ("tlds", "name"),
        "SearchAvailableDomains" => ("available_domains", "domain"),
        _ => return Err(ContractError::Route),
    };
    let list = v.required(key)?.array()?;
    limit(list.len(), 1024)?;
    for (i, item) in list.iter().enumerate() {
        match op {
            "ListDomainHosts" => host(s, item)?,
            "ListDomains" => domain(s, op, item)?,
            "ListRenewableDomains" => renewable(s, item)?,
            "ListTlds" => {
                tld_info(item, None)?;
                let name = item.required("name")?;
                if let Some(Part::Array(selected)) = s.query("tlds")
                    && !selected.iter().any(|v| echo(name, v).is_ok())
                {
                    return Err(ContractError::Scope);
                }
            }
            "SearchAvailableDomains" => available(s, item, false)?,
            _ => return Err(ContractError::Route),
        }
        unique(prior(list, i)?, item, id)?;
    }
    if op == "SearchAvailableDomains"
        && let Some(exact) = v.get("exact_match_domain")?
    {
        if !matches!(s.query("include_exact_match"), Some(Part::Bool(true))) {
            return Err(ContractError::Scope);
        }
        available(s, exact, true)?;
    }
    Ok(())
}

pub(super) fn check(s: Subject<'_>, op: &str, v: &Value) -> Result<()> {
    match op {
        "GetDomain"
        | "LockDomainTransfer"
        | "UnlockDomainTransfer"
        | "UpdateDomain"
        | "EnableDomainDNSSEC"
        | "DisableDomainDNSSEC"
        | "EnableDomainAutoRenew"
        | "DisableDomainAutoRenew" => domain(s, op, v),
        "GetDomainAuthCode" => checked(v.required("auth_code")?, handoff::secret),
        "CheckContactsCompatibility" => contacts::checked_roles(v),
        "CreateContact" | "GetContact" | "UpdateContact" => {
            contacts::observed(s, v)?;
            contacts::assigned(v, Fields(s.fields))
        }
        "ListContacts" => contacts::list(s, v.required("contacts")?.array()?),
        "ListDomains"
        | "ListDomainHosts"
        | "ListRenewableDomains"
        | "ListTlds"
        | "SearchAvailableDomains" => catalog(s, op, v),
        "ListInboundTransfers" | "ListTasks" => tasks::observed(s, op, v),
        "RegisterExternalDomain" => {
            ownership(s, v, true)?;
            echo(v.required("domain")?, Fields(s.fields).need("domain")?)?;
            checked(v.required("validation_token")?, handoff::secret)
        }
        "CreateDomainHost" | "DeleteDomainHost" | "UpdateDomainHost" => host(s, v),
        "BuyDomains" | "RenewDomains" | "TradeDomain" | "TransferInDomain" => {
            orders::observed(s, v)
        }
        "RetryInboundTransfer" | "DeleteExternalDomain" => {
            if let Some(domain) = v.get("domain")? {
                echo(domain, s.get("domain").ok_or(ContractError::Missing)?)?;
            }
            Ok(())
        }
        _ => Err(ContractError::Route),
    }
}
