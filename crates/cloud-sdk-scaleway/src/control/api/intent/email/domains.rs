use super::*;

/// One ASCII DNS name, without a wildcard, address literal or trailing dot.
pub(super) fn name(v: &str) -> Result<()> {
    let Some((_, suffix)) = v.rsplit_once('.') else {
        return Err(ContractError::Value);
    };
    if v.len() > 253
        || !suffix.bytes().any(|b| b.is_ascii_alphabetic())
        || !v.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn bind<'a>(
    s: Subject<'_>,
    source: &'a ControlResponse<GetDomain>,
) -> Result<View<'a, Domain>> {
    let domain = source.data()?;
    same(
        domain.get(Domain::PROJECT_ID)?.required()?,
        project_id(s)?.as_str(),
    )?;
    if let Some(org) = s.account().organization() {
        same(
            domain.get(Domain::ORGANIZATION_ID)?.required()?,
            org.as_str(),
        )?;
    }
    if let Some(id) = s.get("domain_id") {
        same(domain.get(Domain::ID)?.required()?, id.text()?)?;
    }
    Ok(domain)
}

pub(super) fn filter(s: Subject<'_>) -> Result<View<'_, Domain>> {
    let EmailReview::Domain(source) = review(s)? else {
        return Err(ContractError::Intent);
    };
    bind(s, source)
}

pub(super) fn active(domain: &View<'_, Domain>) -> Result<()> {
    let known = domain.get(Domain::STATUS)?.required()?.inspect(|state| {
        matches!(
            state,
            "checked" | "unchecked" | "invalid" | "locked" | "pending" | "autoconfiguring"
        )
    })?;
    if !known || matches!(domain.get(Domain::REVOKED_AT)?, Presence::Value(_)) {
        return Err(ContractError::Intent);
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, op: &str) -> Result<()> {
    if op == ListDomains::ID {
        if let Some(filter) = s.query("name") {
            line(filter.text()?, 253)?;
        }
        return Ok(());
    }
    let source = match (op, review(s)?) {
        (
            CreateDomain::ID,
            EmailReview::Register {
                project,
                name: approved,
                autoconfig,
                accept_tos,
            },
        ) => {
            let domain = text(s, "domain_name")?;
            name(domain)?;
            if project != project_id(s)? || domain != approved {
                return Err(ContractError::Scope);
            }
            if flag(s.get("autoconfig"))?.unwrap_or(false) != autoconfig
                || flag(s.get("accept_tos"))? != accept_tos
            {
                return Err(ContractError::Intent);
            }
            return Ok(());
        }
        (GetDomainLastStatus::ID, EmailReview::Domain(source)) => {
            return bind(s, source).map(|_| ());
        }
        (CheckDomain::ID, EmailReview::Verify(source))
        | (RevokeDomain::ID, EmailReview::Revoke(source)) => source,
        (UpdateDomain::ID, EmailReview::Configure { domain, enabled })
            if flag(s.get("autoconfig"))? == Some(enabled) =>
        {
            domain
        }
        _ => return Err(ContractError::Intent),
    };
    active(&bind(s, source)?)
}

fn records(data: &Value) -> Result<()> {
    for record in ["spf", "dkim", "dmarc", "mx"] {
        if let Some(details) = data.get(record)? {
            // These are observations only, never DNS update instructions.
            line_value(details.required("name")?, 255)?;
            line_value(details.required("value")?, 8192)?;
        }
    }
    Ok(())
}

fn line_value(v: &Value, limit: usize) -> Result<()> {
    v.with_text(|t| line(t, limit))?
}

fn last_status(s: Subject<'_>, data: &Value) -> Result<()> {
    let d = filter(s)?;
    observed(d.get(Domain::ID)?.required()?, data.required("domain_id")?)?;
    observed(
        d.get(Domain::NAME)?.required()?,
        data.required("domain_name")?,
    )?;
    for key in ["spf_record", "dkim_record", "dmarc_record", "mx_record"] {
        // MX is recommended, not required for validation.
        if key == "mx_record" && data.get(key)?.is_none() {
            continue;
        }
        let item = data.required(key)?;
        line_value(item.required("status")?, 64)?;
        if let Some(error) = optional(item, "error")? {
            error.with_text(|v| messages::details(v, 8192))??;
        }
    }
    if let Some(state) = data.get("autoconfig_state")? {
        state.required("enabled")?.boolean()?;
        state.required("autoconfigurable")?.boolean()?;
        if let Some(reason) = state.get("reason")? {
            line_value(reason, 128)?;
        }
    }
    Ok(())
}

fn reputation(item: &Value) -> Result<()> {
    line_value(item.required("status")?, 64)?;
    if item.required("score")?.unsigned()? > 100
        || optional(item, "previous_score")?
            .map(Value::unsigned)
            .transpose()?
            .is_some_and(|v| v > 100)
    {
        return Err(ContractError::Value);
    }
    chronology(item, "previous_scored_at", "scored_at")
}

fn domain(s: Subject<'_>, op: &str, item: &Value) -> Result<()> {
    ownership(s, item, true)?;
    uuid(item.required("id")?)?;
    matches_if(s, "domain_id", item, "id")?;
    let domain_name = item.required("name")?;
    domain_name.with_text(name)??;
    equal(item.required("region")?, "fr-par")?;
    let status = item.required("status")?;
    line_value(status, 64)?;
    filtered(s, "status", status)?;
    if optional(item, "revoked_at")?.is_some() && !status.with_text(|v| v == "revoked")? {
        return Err(ContractError::Combination);
    }
    chronology(item, "created_at", "revoked_at")?;
    if let Some(stats) = item.get("statistics")? {
        messages::statistics(stats, false)?;
    }
    if let Some(rep) = item.get("reputation")? {
        reputation(rep)?;
    }
    if let Some(rr) = item.get("records")? {
        records(rr)?;
    }
    for key in ["spf_config", "dkim_config"] {
        if let Some(value) = item.get(key)? {
            value.with_text(|v| messages::details(v, 8192))??;
        }
    }
    if let Some(error) = optional(item, "last_error")? {
        error.with_text(|v| messages::details(v, 8192))??;
    }
    if op == CreateDomain::ID {
        let expected = text(s, "domain_name")?;
        if !domain_name.with_text(|v| v.eq_ignore_ascii_case(expected))? {
            return Err(ContractError::Scope);
        }
        if item.required("autoconfig")?.boolean()? != flag(s.get("autoconfig"))?.unwrap_or(false) {
            return Err(ContractError::Scope);
        }
    } else if matches!(op, CheckDomain::ID | RevokeDomain::ID | UpdateDomain::ID) {
        let source = match review(s)? {
            EmailReview::Verify(d)
            | EmailReview::Revoke(d)
            | EmailReview::Configure { domain: d, .. } => d,
            _ => return Err(ContractError::Intent),
        };
        let current = bind(s, source)?;
        observed(current.get(Domain::NAME)?.required()?, domain_name)?;
        observed(
            current.get(Domain::ORGANIZATION_ID)?.required()?,
            item.required("organization_id")?,
        )?;
        if let Some(expected) = flag(s.get("autoconfig"))?
            && item.required("autoconfig")?.boolean()? != expected
        {
            return Err(ContractError::Scope);
        }
        if op == RevokeDomain::ID {
            equal(status, "revoked")?;
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    if op == GetDomainLastStatus::ID {
        return last_status(s, data);
    }
    if op == ListDomains::ID {
        let domains = data.required("domains")?.array()?;
        unique(domains, Some("id"), 1000)?;
        for item in domains {
            domain(s, op, item)?;
        }
        return Ok(());
    }
    domain(s, op, data)
}
