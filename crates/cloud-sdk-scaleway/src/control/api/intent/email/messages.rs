use super::*;

// Provider diagnostics can contain several lines. They are never headers,
// new request destinations, or evidence that delivery succeeded.
pub(super) fn details(v: &str, max: usize) -> Result<()> {
    if v.len() > max {
        return Err(ContractError::Limit);
    }
    if v.contains(|ch: char| ch.is_control() && !matches!(ch, '\r' | '\n' | '\t')) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn date(s: Subject<'_>, name: &str) -> Result<Option<Timestamp>> {
    s.query(name)
        .map(|p| Ok(Timestamp::parse(p.text()?)?))
        .transpose()
}

fn prior(s: Subject<'_>) -> Result<View<'_, Email>> {
    let EmailReview::Cancel(source) = review(s)? else {
        return Err(ContractError::Intent);
    };
    let email = source.data()?;
    same(
        email.get(Email::PROJECT_ID)?.required()?,
        project_id(s)?.as_str(),
    )?;
    same(email.get(Email::ID)?.required()?, text(s, "email_id")?)?;
    if !email
        .get(Email::STATUS)?
        .required()?
        .inspect(|state| matches!(state, "new" | "sending"))?
    {
        return Err(ContractError::Intent);
    }
    Ok(email)
}

pub(super) fn request(s: Subject<'_>, op: &str) -> Result<()> {
    if op == CancelEmail::ID {
        return prior(s).map(|_| ());
    }
    if s.query("mail_to").is_some() && s.query("mail_rcpt").is_some() {
        return Err(ContractError::Combination);
    }
    for key in ["mail_from", "mail_to", "mail_rcpt"] {
        if let Some(address) = s.query(key) {
            send::mailbox(address.text()?)?;
        }
    }
    for key in ["subject", "search"] {
        if let Some(input) = s.query(key) {
            line(input.text()?, 1024)?;
        }
    }
    if let (Some(since), Some(until)) = (date(s, "since")?, date(s, "until")?)
        && since >= until
    {
        return Err(ContractError::Combination);
    }
    if s.query("domain_id").is_some() {
        let domain = domains::filter(s)?;
        if let Some(sender) = s.query("mail_from") {
            sender_domain(&domain, sender.text()?)?;
        }
    } else if s.query("project_id").is_none() {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn sender_domain(domain: &View<'_, Domain>, sender: &str) -> Result<()> {
    let name = send::mailbox(sender)?;
    if !domain
        .get(Domain::NAME)?
        .required()?
        .inspect(|v| name.eq_ignore_ascii_case(v))?
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn statistics(data: &Value, full: bool) -> Result<()> {
    let total = data.required("total_count")?.unsigned()?;
    let mut counted = 0u64;
    for name in [
        "sent_count",
        "failed_count",
        "canceled_count",
        "new_count",
        "sending_count",
    ] {
        if !full && matches!(name, "new_count" | "sending_count") {
            continue;
        }
        counted = counted
            .checked_add(data.required(name)?.unsigned()?)
            .ok_or(ContractError::Limit)?;
    }
    // Domain statistics omit transient states.
    if counted > total || (full && counted != total) {
        return Err(ContractError::Combination);
    }
    Ok(())
}

fn tries(item: &Value) -> Result<()> {
    let Some(history) = item.get("last_tries")? else {
        return Ok(());
    };
    let attempts = history.array()?;
    if attempts.len() > 3
        || u64::try_from(attempts.len()).map_err(|_| ContractError::Limit)?
            > item.required("try_count")?.unsigned()?
    {
        return Err(ContractError::Limit);
    }
    for (i, attempt) in attempts.iter().enumerate() {
        let rank = attempt.required("rank")?.unsigned()?;
        for other in attempts.iter().take(i) {
            if other.required("rank")?.unsigned()? == rank {
                return Err(ContractError::Duplicate);
            }
        }
        // Code 0 is an attempt that did not reach an SMTP server.
        if !matches!(attempt.required("code")?.signed()?, 0 | 200..=599) {
            return Err(ContractError::Value);
        }
        attempt
            .required("message")?
            .with_text(|v| details(v, 8192))??;
        if let (Some(start), Some(at)) =
            (instant(item, "created_at")?, instant(attempt, "tried_at")?)
            && at < start
        {
            return Err(ContractError::Combination);
        }
    }
    Ok(())
}

fn activity(s: Subject<'_>, item: &Value) -> Result<()> {
    chronology(item, "created_at", "updated_at")?;
    let status = item.required("status")?;
    status.with_text(|v| line(v, 64))??;
    filtered(s, "statuses", status)?;
    if let Some(note) = optional(item, "status_details")? {
        note.with_text(|v| details(v, 8192))??;
    }
    let flags = item
        .get("flags")?
        .map(Value::array)
        .transpose()?
        .unwrap_or_default();
    unique(flags, None, 32)?;
    if s.query("flags").is_some() {
        if flags.is_empty() {
            return Err(ContractError::Scope);
        }
        for flag in flags {
            filtered(s, "flags", flag)?;
        }
    }
    tries(item)
}

fn list_entry(s: Subject<'_>, item: &Value) -> Result<()> {
    matches_if(s, "message_id", item, "message_id")?;
    matches_if(s, "mail_from", item, "mail_from")?;
    matches_if(s, "mail_rcpt", item, "mail_rcpt")?;
    matches_if(s, "mail_to", item, "mail_rcpt")?;
    matches_if(s, "subject", item, "subject")?;
    if s.query("domain_id").is_some() {
        let domain = domains::filter(s)?;
        item.required("mail_from")?
            .with_text(|v| sender_domain(&domain, v))??;
    }
    if s.query("since").is_some() || s.query("until").is_some() {
        let at = instant(item, "created_at")?.ok_or(ContractError::Missing)?;
        if date(s, "since")?.is_some_and(|start| at < start)
            || date(s, "until")?.is_some_and(|end| at > end)
        {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

fn message(s: Subject<'_>, op: &str, item: &Value) -> Result<()> {
    ownership(s, item, false)?;
    uuid(item.required("id")?)?;
    matches_if(s, "email_id", item, "id")?;
    let sender = item.required("mail_from")?;
    let recipient = item.required("mail_rcpt")?;
    let kind = item.required("rcpt_type")?;
    sender.with_text(|v| send::mailbox(v).map(|_| ()))??;
    recipient.with_text(|v| send::mailbox(v).map(|_| ()))??;
    kind.with_text(|v| line(v, 64))??;
    if let Some(alias) = item.get("rcpt_to")? {
        alias.with_text(|v| equal(recipient, v))??;
    }
    let subject = item.required("subject")?;
    subject.with_text(|v| line(v, 998))??;
    item.required("message_id")?.with_text(|v| line(v, 998))??;
    activity(s, item)?;
    match op {
        CreateEmail::ID => {
            equal(sender, send::sender(s)?)?;
            equal(subject, text(s, "subject")?)?;
            kind.with_text(|k| recipient.with_text(|addr| send::sent_to(s, k, addr)))???
        }
        CancelEmail::ID => {
            let current = prior(s)?;
            for field in [
                Email::MESSAGE_ID,
                Email::MAIL_FROM,
                Email::MAIL_RCPT,
                Email::RCPT_TYPE,
                Email::SUBJECT,
            ] {
                let expected = item.required(field.name())?;
                observed(current.get(field)?.required()?, expected)?;
            }
            equal(item.required("status")?, "canceled")?;
        }
        ListEmails::ID => list_entry(s, item)?,
        GetEmail::ID => {}
        _ => return Err(ContractError::Route),
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    if matches!(op, GetEmail::ID | CancelEmail::ID) {
        return message(s, op, data);
    }
    let items = data.required("emails")?.array()?;
    unique(items, Some("id"), 100)?;
    if op == CreateEmail::ID {
        let count = parts(s, "to")?
            .len()
            .saturating_add(parts(s, "cc")?.len())
            .saturating_add(parts(s, "bcc")?.len());
        if items.len() != count {
            return Err(ContractError::Combination);
        }
        // A bijection, not a zip: the source does not promise response order.
        unique(items, Some("mail_rcpt"), 100)?;
    }
    for item in items {
        message(s, op, item)?;
    }
    Ok(())
}
