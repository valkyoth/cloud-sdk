use super::*;

mod replies;
pub(super) use replies::response;

type Routes<'a> = MailboxRouting<'a>;

fn aliases(r: Routes<'_>) -> Result<List<'_, Object<Alias>>> {
    r.aliases
        .data()?
        .get(ListAliasesResponse::ALIASES)?
        .required()
}

fn forwardings(r: Routes<'_>) -> Result<List<'_, Object<Forwarding>>> {
    r.forwardings
        .data()?
        .get(ListForwardingsResponse::FORWARDINGS)?
        .required()
}

fn settings(r: Routes<'_>) -> Result<(bool, bool)> {
    let v = r.settings.data()?;
    Ok((
        v.get(MailboxForwarding::ENABLED)?.required()?,
        v.get(MailboxForwarding::KEEP_COPY)?.required()?,
    ))
}

fn alias<'a>(s: Subject<'_>, r: Routes<'a>) -> Result<View<'a, Alias>> {
    let id = text(s, "alias_id")?;
    for item in aliases(r)?.iter() {
        let v = item?;
        if v.get(Alias::ID)?.required()?.inspect(|value| value == id)? {
            return Ok(v);
        }
    }
    Err(ContractError::Scope)
}

fn rule<'a>(s: Subject<'_>, r: Routes<'a>) -> Result<View<'a, Forwarding>> {
    let id = text(s, "forwarding_id")?;
    for item in forwardings(r)?.iter() {
        let v = item?;
        if v.get(Forwarding::ID)?
            .required()?
            .inspect(|value| value == id)?
        {
            return Ok(v);
        }
    }
    Err(ContractError::Scope)
}

fn different(parent: Observed<'_>, email: &str, alias: bool) -> Result<()> {
    let (_, host) = address(email)?;
    parent.inspect(|main| {
        let (_, zone) = address(main)?;
        if alias {
            scope(zone.eq_ignore_ascii_case(host))?;
        }
        valid(!main.eq_ignore_ascii_case(email))
    })?
}

// Each page must be complete, stable and joined to the same parent. A
// filtered, stale or partial view must not authorize delivery changes.
pub(super) fn current(s: Subject<'_>, r: Routes<'_>) -> Result<()> {
    let v = parent(s, r.mailbox)?;
    ready(&v)?;
    let id = v.get(Mailbox::ID)?.required()?;
    let primary = v.get(Mailbox::EMAIL)?.required()?;
    scope(same(
        id,
        r.settings
            .data()?
            .get(MailboxForwarding::MAILBOX_ID)?
            .required()?,
    )?)?;
    complete(r.aliases, 5)?;
    complete(r.forwardings, 5)?;
    for item in aliases(r)?.iter() {
        let a = item?;
        scope(same(id, a.get(Alias::MAILBOX_ID)?.required()?)?)?;
        a.get(Alias::EMAIL)?
            .required()?
            .inspect(|email| different(primary, email, true))??;
        consent(
            a.get(Alias::STATUS)?
                .required()?
                .inspect(|state| state == "ready")?,
        )?;
    }
    for item in forwardings(r)?.iter() {
        let f = item?;
        scope(same(id, f.get(Forwarding::MAILBOX_ID)?.required()?)?)?;
        consent(
            f.get(Forwarding::STATUS)?
                .required()?
                .inspect(|state| state == "ready")?,
        )?;
        let destination = f.get(Forwarding::EMAIL)?.required()?;
        destination.inspect(|email| different(primary, email, false))??;
        destination.inspect(|email| not_alias(r, email))??;
    }
    Ok(())
}

fn not_alias(r: Routes<'_>, email: &str) -> Result<()> {
    for item in aliases(r)?.iter() {
        if item?
            .get(Alias::EMAIL)?
            .required()?
            .inspect(|x| x.eq_ignore_ascii_case(email))?
        {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn available(r: Routes<'_>, email: &str, alias: bool) -> Result<()> {
    let primary = r.mailbox.data()?.get(Mailbox::EMAIL)?.required()?;
    different(primary, email, alias)?;
    not_alias(r, email)?;
    for item in forwardings(r)?.iter() {
        if item?
            .get(Forwarding::EMAIL)?
            .required()?
            .inspect(|x| x.eq_ignore_ascii_case(email))?
        {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn description(s: Subject<'_>) -> Result<Option<&str>> {
    match s.get("description") {
        None | Some(Part::Null) => Ok(None),
        Some(field) => {
            let value = field.text()?;
            plain(value, 1024)?;
            Ok(Some(value))
        }
    }
}

fn policy(s: Subject<'_>, r: Routes<'_>, enabled: bool, keep: bool) -> Result<()> {
    current(s, r)?;
    let (active, stored) = settings(r)?;
    let after = |name, prior| match s.get(name) {
        Some(Part::Bool(value)) => Ok(*value),
        None => Ok(prior),
        _ => Err(ContractError::Value),
    };
    let policy = (after("enabled", active)?, after("keep_copy", stored)?);
    consent(policy == (enabled, keep))?;
    consent((enabled, keep) != (active, stored))?;
    consent(!enabled || !forwardings(r)?.is_empty())
}

fn inventory(s: Subject<'_>, parents: &[&ControlResponse<GetMailbox>]) -> Result<()> {
    limit(parents.len(), 1024)?;
    if s.query("mailbox_id").is_some() {
        scope(parents.len() == 1)?;
    }
    let mut ids = alloc::vec::Vec::new();
    ids.try_reserve_exact(parents.len())
        .map_err(|_| ContractError::Allocation)?;
    for response in parents {
        ids.push(parent(s, response)?.get(Mailbox::ID)?.required()?);
    }
    distinct(&mut ids)
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, change: Change<'_>) -> Result<()> {
    match (spec.key, change) {
        (ListAliases::ID | ListForwardings::ID, Change::Inventory(parents)) => {
            inventory(s, parents)
        }
        (GetAlias::ID | GetForwarding::ID | GetMailboxForwarding::ID, Change::Inspect(mailbox)) => {
            parent(s, mailbox)?;
            Ok(())
        }
        (
            CreateAlias::ID,
            Change::CreateAlias {
                routing: r,
                address: email,
            },
        ) => {
            current(s, r)?;
            limit(aliases(r)?.len(), 4)?;
            local(text(s, "local_part")?)?;
            let (part, _) = address(email)?;
            consent(part == text(s, "local_part")?)?;
            description(s)?;
            available(r, email, true)
        }
        (UpdateAlias::ID, Change::UpdateAlias(r)) => {
            current(s, r)?;
            let previous = alias(s, r)?.get(Alias::DESCRIPTION)?;
            let next = description(s)?.unwrap_or_default();
            match previous {
                Presence::Value(before) => consent(before.inspect(|v| v != next)?),
                _ => consent(!next.is_empty()),
            }
        }
        (DeleteAlias::ID, Change::DeleteAlias(r)) => {
            current(s, r)?;
            alias(s, r)?;
            Ok(())
        }
        (
            CreateForwarding::ID,
            Change::CreateForwarding {
                routing: r,
                destination,
            },
        )
        | (
            UpdateForwarding::ID,
            Change::UpdateForwarding {
                routing: r,
                destination,
            },
        ) => {
            current(s, r)?;
            if spec.key == CreateForwarding::ID {
                limit(forwardings(r)?.len(), 4)?;
            } else {
                rule(s, r)?;
            }
            consent(destination == text(s, "email")?)?;
            available(r, destination, false)
        }
        (DeleteForwarding::ID, Change::DeleteForwarding(r)) => {
            current(s, r)?;
            rule(s, r)?;
            let (enabled, keep) = settings(r)?;
            consent(!enabled || keep || forwardings(r)?.len() > 1)
        }
        (
            UpdateMailboxForwarding::ID,
            Change::ForwardingPolicy {
                routing,
                enabled,
                keep_copy,
            },
        ) => policy(s, routing, enabled, keep_copy),
        _ => Err(ContractError::Intent),
    }
}
