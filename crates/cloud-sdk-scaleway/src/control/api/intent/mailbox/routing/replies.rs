use super::*;

fn owner<'a>(change: Change<'a>, id: Observed<'_>) -> Result<&'a ControlResponse<GetMailbox>> {
    let source = match change {
        Change::Inventory(parents) => {
            for source in parents {
                if same(id, source.data()?.get(Mailbox::ID)?.required()?)? {
                    return Ok(source);
                }
            }
            return Err(ContractError::Scope);
        }
        Change::Inspect(parent) => parent,
        Change::CreateAlias { routing, .. }
        | Change::UpdateAlias(routing)
        | Change::DeleteAlias(routing)
        | Change::CreateForwarding { routing, .. }
        | Change::UpdateForwarding { routing, .. }
        | Change::DeleteForwarding(routing)
        | Change::ForwardingPolicy { routing, .. } => routing.mailbox,
        _ => return Err(ContractError::Intent),
    };
    scope(same(id, source.data()?.get(Mailbox::ID)?.required()?)?)?;
    Ok(source)
}

fn check_description(s: Subject<'_>, v: &Value) -> Result<()> {
    let expected = description(s)?;
    let actual = v.get("description")?;
    if let Some(value) = actual {
        value.with_text(|t| plain(t, 1024))??;
    }
    if s.get("description").is_some() {
        let target = expected.unwrap_or_default();
        match actual {
            Some(value) => equal(value, target)?,
            None => scope(target.is_empty())?,
        }
    }
    Ok(())
}

fn checked_alias(s: Subject<'_>, v: &Value, change: Change<'_>) -> Result<()> {
    status(s, v, &["provisioning", "ready", "deleting"])?;
    check_description(s, v)?;
    let email = read(v, "email")?;
    let id = identifier(v, "id")?;
    if let Some(path) = s.path("alias_id") {
        matches_id(id, path.text()?)?;
    }
    match change {
        Change::CreateAlias { routing, address } => {
            matches_id(email, address)?;
            for item in aliases(routing)?.iter() {
                scope(!same(id, item?.get(Alias::ID)?.required()?)?)?;
            }
            valid(read(v, "status")?.inspect(|t| t != "deleting")?)
        }
        Change::UpdateAlias(r) | Change::DeleteAlias(r) => {
            scope(same(email, alias(s, r)?.get(Alias::EMAIL)?.required()?)?)?;
            let deleting = matches!(change, Change::DeleteAlias(_));
            valid(read(v, "status")?.inspect(|t| (t == "deleting") == deleting)?)
        }
        Change::Inventory(_) | Change::Inspect(_) => Ok(()),
        _ => Err(ContractError::Intent),
    }
}

fn checked_rule(s: Subject<'_>, v: &Value, change: Change<'_>) -> Result<()> {
    status(s, v, &["provisioning", "ready", "updating", "deleting"])?;
    let email = read(v, "email")?;
    let id = identifier(v, "id")?;
    if let Some(path) = s.path("forwarding_id") {
        matches_id(id, path.text()?)?;
    }
    match change {
        Change::CreateForwarding {
            routing,
            destination,
        } => {
            matches_id(email, destination)?;
            for item in forwardings(routing)?.iter() {
                scope(!same(id, item?.get(Forwarding::ID)?.required()?)?)?;
            }
            valid(read(v, "status")?.inspect(|t| matches!(t, "ready" | "provisioning"))?)
        }
        Change::UpdateForwarding { destination, .. } => {
            matches_id(email, destination)?;
            valid(read(v, "status")?.inspect(|t| matches!(t, "ready" | "updating"))?)
        }
        Change::DeleteForwarding(r) => {
            scope(same(
                email,
                rule(s, r)?.get(Forwarding::EMAIL)?.required()?,
            )?)?;
            valid(read(v, "status")?.inspect(|t| t == "deleting")?)
        }
        Change::Inventory(_) | Change::Inspect(_) => Ok(()),
        _ => Err(ContractError::Intent),
    }
}

fn checked_policy(v: &Value, change: Change<'_>) -> Result<()> {
    let active = v.required("enabled")?.boolean()?;
    let stored = v.required("keep_copy")?.boolean()?;
    match change {
        Change::Inspect(_) => Ok(()),
        Change::ForwardingPolicy {
            enabled, keep_copy, ..
        } => scope(active == enabled && stored == keep_copy),
        _ => Err(ContractError::Intent),
    }
}

fn page_budget(change: Change<'_>, items: &[Value], data: &Value) -> Result<()> {
    if let Change::Inventory(parents) = change {
        let maximum = parents.len().checked_mul(5).ok_or(ContractError::Limit)?;
        let total = validation::unsigned(data.required("total_count")?)?;
        limit(
            usize::try_from(total).map_err(|_| ContractError::Limit)?,
            maximum,
        )?;
        for (i, row) in items.iter().enumerate() {
            let id = read(row, "mailbox_id")?;
            let address = read(row, "email")?;
            let mut count = 1usize;
            for other in items.iter().take(i) {
                if same(id, read(other, "mailbox_id")?)? {
                    count = count.checked_add(1).ok_or(ContractError::Limit)?;
                    limit(count, 5)?;
                    if address.inspect(|a| {
                        read(other, "email")?.inspect(|b| a.eq_ignore_ascii_case(b))
                    })?? {
                        return Err(ContractError::Duplicate);
                    }
                }
            }
        }
    }
    Ok(())
}

pub(in super::super) fn response(
    s: Subject<'_>,
    spec: &Spec,
    items: &[Value],
    data: &Value,
) -> Result<()> {
    let change = bound(s, spec)?;
    for v in items {
        audit(v)?;
        let mailbox = identifier(v, "mailbox_id")?;
        let source = owner(change, mailbox)?;
        let main = parent(s, source)?.get(Mailbox::EMAIL)?.required()?;
        match spec.key {
            GetAlias::ID
            | ListAliases::ID
            | CreateAlias::ID
            | UpdateAlias::ID
            | DeleteAlias::ID => {
                read(v, "email")?.inspect(|email| different(main, email, true))??;
                checked_alias(s, v, change)?;
            }
            GetForwarding::ID
            | ListForwardings::ID
            | CreateForwarding::ID
            | UpdateForwarding::ID
            | DeleteForwarding::ID => {
                read(v, "email")?.inspect(|email| different(main, email, false))??;
                checked_rule(s, v, change)?;
            }
            GetMailboxForwarding::ID | UpdateMailboxForwarding::ID => checked_policy(v, change)?,
            _ => return Err(ContractError::Route),
        }
    }
    page_budget(change, items, data)
}
