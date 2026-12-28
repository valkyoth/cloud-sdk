use super::*;
use d::{Endpoint as E, Volume as V};

fn retained(old: &View<'_, D>, seq: &[Value]) -> Result<()> {
    let before = old.get(D::ENDPOINTS)?.required()?;
    same(before.len() == seq.len())?;
    for previous in before.iter() {
        let previous = previous?;
        previous.get(E::ID)?.required()?.inspect(|id| {
            let item = seq
                .iter()
                .find(|row| row.required("id").is_ok_and(|val| equal(val, id).is_ok()))
                .ok_or(ContractError::Scope)?;
            if let Presence::Value(net) = previous.get(E::PRIVATE_NETWORK)? {
                net.get(d::EndpointPrivateNetworkDetails::PRIVATE_NETWORK_ID)?
                    .required()?
                    .inspect(|x| {
                        equal(
                            item.required("private_network")?
                                .required("private_network_id")?,
                            x,
                        )
                    })?
            } else {
                same(optional(item, "public")?.is_some())
            }
        })??;
    }
    Ok(())
}

fn distinct(seq: &[Value]) -> Result<()> {
    for (i, v) in seq.iter().enumerate() {
        for old in seq.iter().take(i) {
            match (
                optional(v, "private_network")?,
                optional(old, "private_network")?,
            ) {
                (None, None) => return Err(ContractError::Duplicate),
                (Some(a), Some(b)) => {
                    let earlier = b.required("private_network_id")?;
                    if a.required("private_network_id")?
                        .with_text(|x| equal(earlier, x).is_ok())?
                    {
                        return Err(ContractError::Duplicate);
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn storage(v: &Value, t: &str, n: u64) -> Result<()> {
    let vol = v.required("volume")?;
    equal(vol.required("type")?, t)?;
    same(get_num(vol, "size_bytes")? == n)
}

fn changed(v: &Value, old: &View<'_, D>, change: Change<'_>) -> Result<()> {
    for f in [D::NODE_TYPE, D::VERSION] {
        let expected = v.required(f.name())?;
        old.get(f)?.required()?.inspect(|x| equal(expected, x))??;
    }
    match change {
        Change::Metadata(Some(name), _) => equal(v.required("name")?, name)?,
        _ => old
            .get(D::NAME)?
            .required()?
            .inspect(|x| equal(v.required("name")?, x))??,
    }
    if let Change::Metadata(_, Some(tags)) = change {
        equals(v, "tags", tags)?;
    } else {
        let tags = old.get(D::TAGS)?.required()?;
        let seq = v.required("tags")?.array()?;
        same(tags.len() == seq.len())?;
        for entry in tags.iter() {
            same(entry?.inspect(|t| seq.iter().any(|e| equal(e, t).is_ok()))?)?;
        }
    }
    let prior = old.get(D::NODE_COUNT)?.required()?;
    let count = get_num(v, "node_count")?;
    let running = v.required("status")?.with_text(|x| x == "upgrading")?;
    match change {
        Change::Nodes(desired) => {
            same(count == u64::from(desired) || running && count == u64::from(prior))?
        }
        _ => same(count == u64::from(prior))?,
    }
    if let Presence::Value(vol) = old.get(D::VOLUME)? {
        let bytes = vol.get(V::SIZE_BYTES)?.required()?;
        vol.get(V::TYPE_)?.required()?.inspect(|t| {
            if let Change::Grow(desired, _) = change
                && (!running || get_num(v.required("volume")?, "size_bytes")? != bytes)
            {
                return storage(v, t, desired);
            }
            storage(v, t, bytes)
        })??;
    } else {
        same(optional(v, "volume")?.is_none())?;
    }
    retained(old, v.required("endpoints")?.array()?)
}

pub(super) fn check(s: Subject<'_>, op: &str, v: &Value, a: Action<'_>) -> Result<()> {
    regional(s, v)?;
    v.required("organization_id")?;
    v.required("project_id")?;
    identity(s, v, "deployment_id")?;
    srn(s, v, "deployments", v.required("id")?, None)?;
    for key in ["name", "node_type", "version", "status"] {
        check_text(v, key, 255)?;
    }
    valid(get_num(v, "node_count")? > 0)?;
    strings(v, "tags", 64, 128)?;
    if let Some(vol) = optional(v, "volume")? {
        vol.required("type")?.with_text(capacity::class)??;
        valid(get_num(vol, "size_bytes")? > 0)?;
    }
    let approved = if let Deploy(p) = a {
        Some(p.endpoints)
    } else {
        None
    };
    each(v, "endpoints", "id", 16, |e| {
        if let Some(parent) = e.get("deployment_id")? {
            v.required("id")?.with_text(|x| equal(parent, x))??;
        }
        endpoints::check(s, e, approved)
    })?;
    let seq = v.required("endpoints")?.array()?;
    distinct(seq)?;
    let status = v.required("status")?;
    match a {
        Deploy(p) => {
            valid(
                status
                    .with_text(|x| matches!(x, "creating" | "initializing" | "ready" | "error"))?,
            )?;
            if status.with_text(|x| x == "ready")? {
                same(seq.len() == p.endpoints.len())?;
            }
            for key in ["name", "version", "node_type", "node_count"] {
                echo_input(s, v, key)?;
            }
            equals(v, "tags", p.tags)?;
            if let Some((t, n)) = p.volume {
                storage(v, t, n)?;
            } else {
                same(optional(v, "volume")?.is_none())?;
            }
        }
        Deployment(_, Change::Destroy) => equal(status, "deleting")?,
        Deployment(old, change) => {
            valid(status.with_text(|x| matches!(x, "ready" | "upgrading" | "error"))?)?;
            changed(v, old, change)?;
        }
        Inspect if op == "ListDeployments" => {
            if let Some(needle) = text(s, "name")? {
                same(v.required("name")?.with_text(|x| x.contains(needle))?)?;
            }
            if s.get("tags").is_some() {
                let tags = items(s, "tags")?;
                same(
                    v.required("tags")?
                        .array()?
                        .iter()
                        .any(|t| tags.iter().any(|part| echo(t, part).is_ok())),
                )?;
            }
        }
        Get(_) => {}
        _ => return Err(ContractError::Intent),
    }
    Ok(())
}
