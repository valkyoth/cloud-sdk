use super::*;

fn batch_entries(s: Subject<'_>) -> Result<&[Part<'_>]> {
    let Some(Part::Array(items)) = s.get("mailboxes") else {
        return Err(ContractError::Missing);
    };
    if items.is_empty() {
        return Err(ContractError::Missing);
    }
    limit(items.len(), 20)?;
    Ok(items)
}

fn entry<'a>(item: &Part<'a>, key: &str) -> Result<&'a str> {
    let Part::Object(fields) = item else {
        return Err(ContractError::Value);
    };
    input::find(fields, Location::Body, key)
        .ok_or(ContractError::Missing)?
        .text()
}

fn provision(
    s: Subject<'_>,
    source: &ControlResponse<GetDomain>,
    inventory: &ControlResponse<ListMailboxes>,
    reserved: &[&str],
    term: MailboxTerm,
) -> Result<()> {
    let domain = domains::verified(s, source)?;
    consent(
        domain
            .get(Domain::STATUS)?
            .required()?
            .inspect(|state| state == "ready")?,
    )?;
    consent(term != MailboxTerm::Canceled && term.wire() == text(s, "subscription_period")?)?;
    complete(inventory, 20)?;
    let mailboxes = inventory
        .data()?
        .get(ListMailboxesResponse::MAILBOXES)?
        .required()?;
    let zone = domain.get(Domain::NAME)?.required()?;
    let items = batch_entries(s)?;
    limit(items.len().saturating_add(mailboxes.len()), 20)?;
    limit(reserved.len(), 1024)?;
    for name in reserved {
        local(name)?;
    }
    let mut count = 0u64;
    let domain_id = text(s, "domain_id")?;
    for mailbox in mailboxes.iter() {
        let v = mailbox?;
        verify_account(
            s.account(),
            v.get(Mailbox::ORGANIZATION_ID)?.required()?,
            v.get(Mailbox::PROJECT_ID)?.required()?,
        )?;
        let in_zone = v
            .get(Mailbox::DOMAIN_ID)?
            .required()?
            .inspect(|id| id == domain_id)?;
        v.get(Mailbox::EMAIL)?.required()?.inspect(|email| {
            let (part, host) = address(email)?;
            scope(zone.inspect(|name| name.eq_ignore_ascii_case(host))? == in_zone)?;
            if in_zone {
                count = count.checked_add(1).ok_or(ContractError::Limit)?;
                for item in items {
                    if part.eq_ignore_ascii_case(entry(item, "local_part")?) {
                        return Err(ContractError::Duplicate);
                    }
                }
            }
            Ok(())
        })??;
    }
    consent(count == domain.get(Domain::MAILBOX_TOTAL_COUNT)?.required()?)?;
    for (i, item) in items.iter().enumerate() {
        let name = entry(item, "local_part")?;
        local(name)?;
        limit(
            zone.inspect(|z| z.len())?
                .saturating_add(1)
                .saturating_add(name.len()),
            254,
        )?;
        password(entry(item, "password")?)?;
        if reserved.iter().any(|v| v.eq_ignore_ascii_case(name)) {
            return Err(ContractError::Duplicate);
        }
        for earlier in items.iter().take(i) {
            if entry(earlier, "local_part")?.eq_ignore_ascii_case(name) {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, change: Change<'_>) -> Result<()> {
    match (spec.key, change) {
        (
            BatchCreateMailboxes::ID,
            Change::Provision {
                domain,
                inventory,
                reserved,
                term,
            },
        ) => provision(s, domain, inventory, reserved, term),
        (
            UpdateMailbox::ID,
            Change::UpdateMailbox {
                mailbox,
                renewal,
                replace_password,
            },
        ) => {
            let v = parent(s, mailbox)?;
            ready(&v)?;
            let requested = s.get("subscription_period").map(Part::text).transpose()?;
            consent(requested == renewal.map(MailboxTerm::wire))?;
            if let Some(new) = requested {
                let prior = match v.get(Mailbox::NEXT_SUBSCRIPTION_PERIOD)? {
                    Presence::Value(t) => t,
                    _ => v.get(Mailbox::SUBSCRIPTION_PERIOD)?.required()?,
                };
                consent(prior.inspect(|actual| actual != new)?)?;
            }
            consent(s.get("new_password").is_some() == replace_password)?;
            if replace_password {
                password(text(s, "new_password")?)?;
            }
            consent(renewal.is_some() || replace_password)
        }
        (DeleteMailbox::ID, Change::DeleteMailbox(routes)) => routing::current(s, routes),
        (RestoreMailbox::ID, Change::RestoreMailbox { mailbox, now }) => {
            let v = parent(s, mailbox)?;
            consent(
                v.get(Mailbox::STATUS)?
                    .required()?
                    .inspect(|state| state == "deletion_scheduled")?,
            )?;
            for field in [Mailbox::CREATED_AT, Mailbox::UPDATED_AT] {
                if let Presence::Value(when) = v.get(field)? {
                    consent(when.inspect(Timestamp::parse)?? <= now)?;
                }
            }
            let cutoff = v.get(Mailbox::DELETION_SCHEDULED_AT)?.required()?;
            consent(cutoff.inspect(Timestamp::parse)?? > now)
        }
        _ => Err(ContractError::Intent),
    }
}

fn subscription<'a>(v: &'a Value, key: &str) -> Result<Option<Observed<'a>>> {
    let Some(value) = v.get(key)? else {
        return Ok(None);
    };
    let term = Observed::text(value)?;
    valid(term.inspect(|s| matches!(s, "monthly" | "yearly" | "canceled"))?)?;
    Ok(Some(term))
}

fn timeline(v: &Value) -> Result<()> {
    audit(v)?;
    let term = subscription(v, "subscription_period")?;
    let next = subscription(v, "next_subscription_period")?;
    let start = time(v, "subscription_period_started_at")?;
    let renewal = time(v, "next_subscription_period_starts_at")?;
    valid((start.is_none() || term.is_some()) && (renewal.is_none() || next.is_some()))?;
    if let (Some(a), Some(b)) = (start, renewal) {
        valid(b > a)?;
    }
    let cutoff = time(v, "deletion_scheduled_at")?;
    if read(v, "status")?.inspect(|s| s == "deletion_scheduled")? && cutoff.is_none() {
        return Err(ContractError::Missing);
    }
    if let Some(end) = cutoff {
        for key in ["created_at", "updated_at"] {
            valid(time(v, key)?.is_none_or(|t| t <= end))?;
        }
    }
    Ok(())
}

fn checked(s: Subject<'_>, v: &Value) -> Result<()> {
    identity(s, v, "mailbox_id")?;
    let domain = identifier(v, "domain_id")?;
    if let Some(expected) = s.get("domain_id") {
        matches_id(domain, expected.text()?)?;
    }
    read(v, "email")?.inspect(|s| address(s).map(|_| ()))??;
    status(
        s,
        v,
        &[
            "creating",
            "waiting_payment",
            "waiting_domain",
            "ready",
            "deletion_scheduled",
            "locked",
            "renewing",
            "deleting",
            "restoring",
            "payment_failed",
        ],
    )?;
    timeline(v)
}

pub(super) fn batch(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let Change::Provision {
        domain,
        term,
        inventory,
        ..
    } = bound(s, spec)?
    else {
        return Err(ContractError::Intent);
    };
    let existing = inventory
        .data()?
        .get(ListMailboxesResponse::MAILBOXES)?
        .required()?;
    let zone = domain.data()?.get(Domain::NAME)?.required()?;
    let items = batch_entries(s)?;
    let created = data.required("mailboxes")?.array()?;
    scope(created.len() == items.len())?;
    unique(created)?;
    // Server order is not authority: match every local part exactly once.
    let mut matched = [false; 20];
    for mailbox in created {
        checked(s, mailbox)?;
        let id = identifier(mailbox, "id")?;
        for old in existing.iter() {
            if same(id, old?.get(Mailbox::ID)?.required()?)? {
                return Err(ContractError::Duplicate);
            }
        }
        valid(time(mailbox, "deletion_scheduled_at")?.is_none())?;
        valid(read(mailbox, "status")?.inspect(|state| {
            matches!(
                state,
                "creating" | "waiting_payment" | "waiting_domain" | "ready"
            )
        })?)?;
        matches_id(read(mailbox, "subscription_period")?, term.wire())?;
        if let Some(next) = subscription(mailbox, "next_subscription_period")? {
            matches_id(next, term.wire())?;
        }
        read(mailbox, "email")?.inspect(|email| {
            let (part, host) = address(email)?;
            scope(zone.inspect(|name| name.eq_ignore_ascii_case(host))?)?;
            for (i, item) in items.iter().enumerate() {
                if entry(item, "local_part")? == part {
                    let seen = matched.get_mut(i).ok_or(ContractError::Limit)?;
                    if *seen {
                        return Err(ContractError::Duplicate);
                    }
                    *seen = true;
                    return Ok(());
                }
            }
            Err(ContractError::Scope)
        })??;
    }
    Ok(())
}

fn commitment(before: &View<'_, Mailbox>, v: &Value, renewal: Option<MailboxTerm>) -> Result<()> {
    // A changed commitment can take effect now or at the next renewal.
    // In particular a password-only patch cannot also approve a term change.
    let prior = before.get(Mailbox::SUBSCRIPTION_PERIOD)?.required()?;
    let current = read(v, "subscription_period")?;
    let effective = subscription(v, "next_subscription_period")?.unwrap_or(current);
    if let Some(term) = renewal {
        matches_id(effective, term.wire())?;
        scope(same(current, prior)? || same(current, effective)?)?;
    } else {
        let scheduled = match before.get(Mailbox::NEXT_SUBSCRIPTION_PERIOD)? {
            Presence::Value(t) => t,
            _ => prior,
        };
        scope(same(current, prior)? && same(effective, scheduled)?)?;
    }
    if renewal != Some(MailboxTerm::Canceled) {
        valid(time(v, "deletion_scheduled_at")?.is_none())?;
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, v: &Value) -> Result<()> {
    checked(s, v)?;
    if matches!(spec.key, GetMailbox::ID | ListMailboxes::ID) {
        return Ok(());
    }
    let state = read(v, "status")?;
    let source = match (spec.key, bound(s, spec)?) {
        (
            UpdateMailbox::ID,
            Change::UpdateMailbox {
                mailbox, renewal, ..
            },
        ) => {
            commitment(&parent(s, mailbox)?, v, renewal)?;
            valid(state.inspect(|t| {
                matches!(t, "ready" | "renewing" | "waiting_payment")
                    || t == "deletion_scheduled" && renewal == Some(MailboxTerm::Canceled)
            })?)?;
            mailbox
        }
        (DeleteMailbox::ID, Change::DeleteMailbox(routes)) => {
            valid(state.inspect(|t| matches!(t, "deleting" | "deletion_scheduled"))?)?;
            routes.mailbox
        }
        (RestoreMailbox::ID, Change::RestoreMailbox { mailbox, .. }) => {
            valid(state.inspect(|t| {
                matches!(t, "restoring" | "ready" | "waiting_payment" | "renewing")
            })?)?;
            valid(time(v, "deletion_scheduled_at")?.is_none())?;
            mailbox
        }
        _ => return Err(ContractError::Intent),
    };
    let before = parent(s, source)?;
    scope(same(
        read(v, "email")?,
        before.get(Mailbox::EMAIL)?.required()?,
    )?)?;
    scope(same(
        read(v, "domain_id")?,
        before.get(Mailbox::DOMAIN_ID)?.required()?,
    )?)
}
