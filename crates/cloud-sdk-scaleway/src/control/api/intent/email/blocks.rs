use super::*;

pub(super) fn request(s: Subject<'_>, op: &str) -> Result<()> {
    match (op, review(s)?) {
        (ListBlocklists::ID, EmailReview::Domain(domain)) => {
            domains::bind(s, domain)?;
            if let Some(email) = s.query("email") {
                send::mailbox(email.text()?)?;
            }
        }
        (
            BulkCreateBlocklists::ID,
            EmailReview::Suppress {
                domain,
                emails,
                kind,
            },
        ) => {
            domains::active(&domains::bind(s, domain)?)?;
            let inputs = parts(s, "emails")?;
            if inputs.is_empty() || inputs.len() > 100 {
                return Err(ContractError::Limit);
            }
            if inputs.len() != emails.len() || text(s, "type")? != kind || kind == "unknown_type" {
                return Err(ContractError::Intent);
            }
            if let Some(reason) = s.get("reason") {
                line(reason.text()?, 1024)?;
            }
            for (i, (actual, expected)) in inputs.iter().zip(emails).enumerate() {
                let email = actual.text()?;
                send::mailbox(email)?;
                if email != *expected {
                    return Err(ContractError::Intent);
                }
                if emails.iter().take(i).any(|p| email.eq_ignore_ascii_case(p)) {
                    return Err(ContractError::Duplicate);
                }
            }
        }
        (
            DeleteBlocklist::ID,
            EmailReview::Unblock {
                domain,
                page,
                id,
                email,
                custom,
            },
        ) => {
            let current = domains::bind(s, domain)?;
            domains::active(&current)?;
            if text(s, "blocklist_id")? != id.as_str() {
                return Err(ContractError::Scope);
            }
            let entries = page
                .data()?
                .get(ListBlocklistsResponse::BLOCKLISTS)?
                .required()?;
            for entry in entries.iter() {
                let item = entry?;
                if !item
                    .get(Blocklist::ID)?
                    .required()?
                    .inspect(|v| v == id.as_str())?
                {
                    continue;
                }
                same(item.get(Blocklist::EMAIL)?.required()?, email)?;
                let linked = item.get(Blocklist::DOMAIN_ID)?.required()?;
                current
                    .get(Domain::ID)?
                    .required()?
                    .inspect(|v| same(linked, v))??;
                if item.get(Blocklist::CUSTOM)?.required()? != custom {
                    return Err(ContractError::Intent);
                }
                return Ok(());
            }
            return Err(ContractError::Scope);
        }
        _ => return Err(ContractError::Intent),
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    let items = data.required("blocklists")?.array()?;
    unique(items, Some("id"), 100)?;
    let bulk = op == BulkCreateBlocklists::ID;
    if bulk {
        if items.len() != parts(s, "emails")?.len() {
            return Err(ContractError::Combination);
        }
        unique(items, Some("email"), 100)?;
    }
    for item in items {
        uuid(item.required("id")?)?;
        equal(item.required("domain_id")?, text(s, "domain_id")?)?;
        matches_if(s, "type", item, "type")?;
        item.required("type")?.with_text(|v| line(v, 64))??;
        chronology(item, "created_at", "updated_at")?;
        chronology(item, "created_at", "ends_at")?;
        let email = item.required("email")?;
        email.with_text(|v| send::mailbox(v).map(|_| ()))??;
        let custom = item.required("custom")?.boolean()?;
        if bulk {
            if !custom
                || !parts(s, "emails")?
                    .iter()
                    .any(|entry| echo(email, entry).is_ok())
            {
                return Err(ContractError::Scope);
            }
            matches_if(s, "reason", item, "reason")?;
        } else {
            matches_if(s, "email", item, "email")?;
            if flag(s.query("custom"))?.is_some_and(|approved| approved != custom) {
                return Err(ContractError::Scope);
            }
        }
        if let Some(reason) = item.get("reason")? {
            reason.with_text(|v| messages::details(v, 8192))??;
        }
    }
    Ok(())
}
