use super::*;

struct Container {
    policy: Option<Policy>,
    count: u32,
    protected: bool,
    managed: bool,
    edge: bool,
    vpn: bool,
    scheduled: bool,
}

fn read(s: Subject<'_>, v: &Value) -> Result<Container> {
    entity(s, v, "secrets", "secret_id")?;
    v.required("status")?;
    v.required("type")?.with_text(kind)??;
    v.required("path")?.with_text(path)??;
    if let Some(key) = present(v, "key_id")? {
        key.with_text(id)??;
    }
    let scheduled = time(v, "deletion_requested_at")?.is_some();
    let protected = v.required("protected")?.boolean()?;
    valid(!scheduled || !protected)?;
    let owners = present(v, "used_by")?
        .map(Value::array)
        .transpose()?
        .unwrap_or_default();
    unique(owners, None, 2)?;
    let mut edge = false;
    let mut vpn = false;
    for owner in owners {
        if owner.with_text(|name| name == "edge_services")? {
            edge = true;
        } else {
            vpn = true;
        }
    }
    Ok(Container {
        policy: expiry::returned_policy(v)?,
        count: number(v, "version_count")?,
        protected,
        edge,
        vpn,
        scheduled,
        managed: v.required("managed")?.boolean()?,
    })
}

pub(super) fn secret(s: Subject<'_>, op: &str, v: &Value) -> Result<()> {
    strict::<m::Secret>(v)?;
    let o = read(s, v)?;
    if op == "GetSecret" {
        return Ok(());
    }
    let (settings, count, edge, vpn) = match reviewed(s)?.1 {
        Action::CreateSecret(c) => (c, 0, false, false),
        Action::Secret(previous, change) => {
            let mut c = previous.settings;
            match change {
                Change::Protect => c.protected = true,
                Change::Unprotect => c.protected = false,
                Change::Update(policy) => {
                    if let Some(name) = optional(s, "name")? {
                        c.name = name;
                    }
                    if let Some(path) = optional(s, "path")? {
                        c.path = path;
                    }
                    c.policy = policy.or(c.policy);
                }
                Change::RestoreBefore(_) => (),
                _ => return Err(ContractError::Intent),
            }
            (c, previous.versions, previous.edge, previous.vpn)
        }
        _ => return Err(ContractError::Intent),
    };
    equal(v.required("status")?, "ready")?;
    equal(v.required("type")?, settings.kind.name())?;
    equal(v.required("path")?, settings.path)?;
    equal(v.required("name")?, settings.name)?;
    match (settings.key, present(v, "key_id")?) {
        (Some(id), Some(key)) => equal(key, id.as_str())?,
        (None, None) => (),
        _ => return Err(ContractError::Scope),
    }
    scope(
        !o.managed
            && !o.scheduled
            && o.count == count
            && o.edge == edge
            && o.vpn == vpn
            && o.policy == settings.policy
            && o.protected == settings.protected,
    )
}

pub(super) fn list(s: Subject<'_>, data: &Value) -> Result<()> {
    strict::<m::ListSecretsResponse>(data)?;
    let items = data.required("secrets")?.array()?;
    unique(items, Some("id"), 100)?;
    for item in items {
        let o = read(s, item)?;
        scope(o.scheduled == flag(s, "scheduled_for_deletion")?)?;
        if s.query("ephemeral").is_some() {
            scope(o.policy.is_some() == flag(s, "ephemeral")?)?;
        }
        returned(s, item, "type")?;
        returned(s, item, "path")?;
    }
    Ok(())
}

pub(super) fn catalog(op: &str, data: &Value) -> Result<()> {
    let types = op == "ListSecretTypes";
    let name = if types {
        strict::<m::ListSecretTypesResponse>(data)?;
        "types"
    } else {
        strict::<m::ListTagsResponse>(data)?;
        "tags"
    };
    let items = data.required(name)?.array()?;
    unique(items, None, 100)?;
    for item in items {
        item.with_text(if types { kind } else { tag })??;
    }
    Ok(())
}

pub(super) fn browse(s: Subject<'_>, data: &Value) -> Result<()> {
    strict::<m::BrowseSecretsResponse>(data)?;
    let prefix = required(s, "prefix")?;
    let current = data.required("current_path")?;
    current.with_text(path)??;
    // The SDK accepts a folder or a prefix of one child within that folder.
    let needle = current.with_text(|dir| -> Result<&str> {
        if dir == prefix {
            return Ok("");
        }
        let (parent, needle) = prefix.rsplit_once('/').ok_or(ContractError::Scope)?;
        scope(dir.trim_end_matches('/') == parent)?;
        Ok(needle)
    })??;
    let items = data.required("items")?.array()?;
    unique(items, Some("name"), 100)?;
    for (i, item) in items.iter().enumerate() {
        let name = item.required("name")?;
        name.with_text(label)??;
        scope(name.with_text(|v| v.starts_with(needle))?)?;
        dates(item)?;
        if let Some(secret) = present(item, "secret")? {
            let item_id = secret.required("id")?;
            item_id.with_text(id)??;
            for other in items.iter().take(i) {
                if let Some(peer) = present(other, "secret")?
                    && same(peer.required("id")?, item_id)?
                {
                    return Err(ContractError::Duplicate);
                }
            }
            tags(s, secret)?;
            number(secret, "version_count")?;
            secret.required("protected")?.boolean()?;
            secret.required("type")?.with_text(kind)??;
            returned(s, secret, "type")?;
            expiry::returned_policy(secret)?;
        } else {
            item.required("folder")?;
        }
    }
    Ok(())
}
