use super::*;

fn network(value: &Value) -> Result<Option<&Value>> {
    match (
        optional(value, "private_network")?,
        optional(value, "public_network")?,
    ) {
        (Some(private), None) => Ok(Some(private)),
        (None, Some(_)) => Ok(None),
        _ => Err(ContractError::Combination),
    }
}

fn addresses<'a>(value: &'a Value, key: &str) -> Result<&'a [Value]> {
    Ok(value
        .get(key)?
        .map(Value::array)
        .transpose()?
        .unwrap_or_default())
}

fn check(s: Subject<'_>, value: &Value, size: u64, ready: bool) -> Result<()> {
    value.required("id")?;
    let port = value.get("port")?.map(validation::unsigned).transpose()?;
    if port.is_some_and(|p| p > 65535) || ready && port.is_none_or(|p| p == 0) {
        return Err(ContractError::Value);
    }
    let ips = addresses(value, "ips")?;
    unique(ips, None, IPS)?;
    if ready && ips.is_empty() {
        return Err(ContractError::Missing);
    }
    for ip in ips {
        ip.with_text(ipv4)??;
    }
    if let Some(private) = network(value)? {
        private.required("id")?;
        equal(private.required("zone")?, zone(s)?.as_str())?;
        let configured = addresses(private, "service_ips")?;
        unique(configured, None, IPS)?;
        for (i, item) in configured.iter().enumerate() {
            let host = item.with_text(service_address)??;
            for old in configured.iter().take(i) {
                if host == old.with_text(service_address)?? {
                    return Err(ContractError::Duplicate);
                }
            }
        }
        let fixed = private
            .required("provisioning_mode")?
            .with_text(|v| v == "static")?;
        if fixed
            && ready
            && configured.len() < usize::try_from(size).map_err(|_| ContractError::Limit)?
        {
            return Err(ContractError::Limit);
        }
        if fixed || !configured.is_empty() {
            for ip in ips {
                let host = ip.with_text(ipv4)??;
                if !configured
                    .iter()
                    .any(|entry| entry.with_text(service_address) == Ok(Ok(host)))
                {
                    return Err(ContractError::Scope);
                }
            }
        }
    }
    Ok(())
}

pub(in super::super) fn list(
    s: Subject<'_>,
    items: &[Value],
    size: u64,
    ready: bool,
) -> Result<()> {
    unique(items, Some("id"), MAX)?;
    for (i, item) in items.iter().enumerate() {
        check(s, item, size, ready)?;
        for old in items.iter().take(i) {
            match (network(item)?, network(old)?) {
                (None, None) => return Err(ContractError::Duplicate),
                (Some(a), Some(b))
                    if a.required("id")?
                        .with_text(|id| equal(b.required("id")?, id))?
                        .is_ok() =>
                {
                    return Err(ContractError::Duplicate);
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn matches(value: &Value, target: Target<'_>) -> Result<()> {
    match (network(value)?, target) {
        (None, Target::Public) => Ok(()),
        (Some(private), Target::Private(id, expected)) => {
            equal(private.required("id")?, id)?;
            let mode = private.required("provisioning_mode")?;
            if let Some(expected) = expected {
                equal(mode, "static")?;
                let ips = private.required("service_ips")?.array()?;
                if ips.len() != expected.len()
                    || !ips
                        .iter()
                        .all(|ip| expected.iter().any(|p| echo(ip, p).is_ok()))
                {
                    return Err(ContractError::Scope);
                }
                Ok(())
            } else {
                equal(mode, "ipam")
            }
        }
        _ => Err(ContractError::Scope),
    }
}

fn same_network(item: &Value, old: &View<'_, Endpoint>) -> Result<()> {
    match (network(item)?, old.get(Endpoint::PRIVATE_NETWORK)?) {
        (Some(new), Presence::Value(previous)) => {
            unchanged(
                previous.get(PrivateNetwork::ID)?.required()?,
                new.required("id")?,
            )?;
            let mode = previous
                .get(PrivateNetwork::PROVISIONING_MODE)?
                .required()?;
            unchanged(mode, new.required("provisioning_mode")?)?;
            if mode.inspect(|v| v == "static")? {
                let expected = previous.get(PrivateNetwork::SERVICE_IPS)?.required()?;
                let actual = new.required("service_ips")?.array()?;
                if expected.len() != actual.len() {
                    return Err(ContractError::Scope);
                }
                for ip in expected.iter() {
                    let ip = ip?;
                    if !actual.iter().any(|entry| unchanged(ip, entry).is_ok()) {
                        return Err(ContractError::Scope);
                    }
                }
            }
            Ok(())
        }
        (None, Presence::Absent | Presence::Null) => Ok(()),
        _ => Err(ContractError::Scope),
    }
}

fn retained(items: &[Value], previous: &Endpoints<'_>, except: Option<&str>) -> Result<()> {
    for prior in previous.iter() {
        let prior = prior?;
        let id = prior.get(Endpoint::ID)?.required()?;
        if id.inspect(|key| Some(key) == except)? {
            continue;
        }
        let found = items
            .iter()
            .find(|item| item.required("id").is_ok_and(|v| unchanged(id, v).is_ok()))
            .ok_or(ContractError::Scope)?;
        same_network(found, &prior)?;
    }
    Ok(())
}

pub(in super::super) fn preserved(data: &Value, old: &View<'_, Cluster>) -> Result<()> {
    if let Presence::Value(previous) = old.get(Cluster::ENDPOINTS)? {
        let items = data.required("endpoints")?.array()?;
        if items.len() != previous.len() {
            return Err(ContractError::Scope);
        }
        retained(items, &previous, None)?;
    }
    Ok(())
}

fn applied(
    specs: &[Part<'_>],
    items: &[Value],
    size: u32,
    previous: Option<&Endpoints<'_>>,
) -> Result<()> {
    if items.len() != specs.len().saturating_add(previous.map_or(0, List::len)) {
        return Err(ContractError::Combination);
    }
    if let Some(prior) = previous {
        retained(items, prior, None)?;
    }
    for entry in specs {
        let target = Target::parse(object(entry)?, size)?;
        if !items.iter().any(|item| matches(item, target).is_ok()) {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

pub(in super::super) fn ordered(s: Subject<'_>, data: &Value) -> Result<()> {
    let specs = if s.get("endpoints").is_some() {
        selected(s)?
    } else {
        &[]
    };
    let entries = data.required("endpoints")?.array()?;
    if specs.is_empty() {
        let [one] = entries else {
            return Err(ContractError::Combination);
        };
        return matches(one, Target::Public);
    }
    applied(
        specs,
        entries,
        catalog::size(s.get("cluster_size").ok_or(ContractError::Missing)?)?,
        None,
    )
}

pub(in super::super) fn response(
    s: Subject<'_>,
    op: &str,
    data: &Value,
    evidence: &RedisReview<'_>,
) -> Result<()> {
    let old = evidence.current()?;
    let previous = old.get(Cluster::ENDPOINTS)?.required()?;
    let size = old.get(Cluster::CLUSTER_SIZE)?.required()?;
    if matches!(op, "GetEndpoint" | "UpdateEndpoint") {
        let id = text(s, "endpoint_id")?;
        equal(data.required("id")?, id)?;
        check(
            s,
            data,
            u64::from(size),
            op == "GetEndpoint"
                && old
                    .get(Cluster::STATUS)?
                    .required()?
                    .inspect(|v| v == "ready")?,
        )?;
        return if op == "GetEndpoint" {
            same_network(data, &find(&previous, id)?)
        } else {
            matches(data, Target::parse(s.fields, size)?)
        };
    }
    let items = data.required("endpoints")?.array()?;
    list(s, items, u64::from(size), false)?;
    let prior = if op == "AddEndpoints" {
        if usize::try_from(data.required("total_count")?.unsigned()?) != Ok(items.len()) {
            return Err(ContractError::Combination);
        }
        Some(&previous)
    } else {
        None
    };
    applied(selected(s)?, items, size, prior)
}

pub(in super::super) fn removed(
    s: Subject<'_>,
    data: &Value,
    old: &View<'_, Cluster>,
) -> Result<()> {
    let previous = old.get(Cluster::ENDPOINTS)?.required()?;
    let items = data.required("endpoints")?.array()?;
    if items.len().saturating_add(1) != previous.len() {
        return Err(ContractError::Combination);
    }
    retained(items, &previous, Some(text(s, "endpoint_id")?))
}
