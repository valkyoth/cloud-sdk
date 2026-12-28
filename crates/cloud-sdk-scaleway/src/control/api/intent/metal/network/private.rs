use super::*;
use MetalChange::{Network, Observe};

const MAPPING: &str = "per_private_network_ipam_ip_ids";
const NETWORK: &str = "private_network_id";
const IPAM: &str = "ipam_ip_ids";

pub(super) fn request(s: Subject<'_>, op: &str, v3: bool, change: MetalChange<'_>) -> Result<()> {
    match (op, change) {
        ("ListServerPrivateNetworks", Observe) => {
            scoped(s)?;
            strings(s, IPAM, MAX_IPS, uuid)?;
        }
        ("DeleteServerPrivateNetwork", Network(Change::Remove { current })) => {
            inventory(current)?;
            confirm(current.contains(&required(s, NETWORK)?))?;
        }
        ("AddServerPrivateNetwork", Network(Change::Add { current, interface })) => {
            inventory(current)?;
            if current.len() == MAX_NETWORKS {
                return Err(ContractError::Limit);
            }
            confirm(interface.network == required(s, NETWORK)?)?;
            if current.contains(&interface.network) {
                return Err(ContractError::Duplicate);
            }
            let ips = strings(s, IPAM, MAX_IPS, uuid)?;
            selected(ips, interface.ips)?;
        }
        (
            "SetServerPrivateNetworks",
            Network(Change::Replace {
                current,
                interfaces,
            }),
        ) => {
            inventory(current)?;
            if current.is_empty() && interfaces.is_empty() {
                return Err(ContractError::Missing);
            }
            replacement(s, v3, interfaces)?;
        }
        _ => return Err(ContractError::Intent),
    }
    Ok(())
}

fn inventory(networks: &[&str]) -> Result<()> {
    if networks.len() > MAX_NETWORKS {
        return Err(ContractError::Limit);
    }
    for (index, id) in networks.iter().enumerate() {
        uuid(id)?;
        if networks.iter().take(index).any(|p| p == id) {
            return Err(ContractError::Duplicate);
        }
    }
    Ok(())
}

fn map<'a>(s: Subject<'a>) -> Result<&'a [(&'a str, Part<'a>)]> {
    let Some(Part::Map(entries)) = s.get(MAPPING) else {
        return Err(ContractError::Missing);
    };
    if entries.len() > MAX_NETWORKS {
        return Err(ContractError::Limit);
    }
    Ok(entries)
}

fn replacement(s: Subject<'_>, v3: bool, interfaces: &[MetalInterface<'_>]) -> Result<()> {
    if interfaces.len() > MAX_NETWORKS {
        return Err(ContractError::Limit);
    }
    if !v3 {
        let ids = strings(s, "private_network_ids", MAX_NETWORKS, uuid)?;
        confirm(ids.len() == interfaces.len())?;
        for (id, interface) in ids.iter().zip(interfaces) {
            confirm(id.text()? == interface.network && interface.ips.is_empty())?;
        }
        return Ok(());
    }

    let entries = map(s)?;
    confirm(entries.len() == interfaces.len())?;
    for (index, interface) in interfaces.iter().enumerate() {
        uuid(interface.network)?;
        if interfaces
            .iter()
            .take(index)
            .any(|other| other.network == interface.network)
        {
            return Err(ContractError::Duplicate);
        }
        let Some((_, value)) = entries.iter().find(|(id, _)| *id == interface.network) else {
            return Err(ContractError::Intent);
        };
        // Empty selects the next free address. A null has no documented selection semantics.
        let Part::Array(ids) = value else {
            return Err(ContractError::Value);
        };
        if ids.len() > MAX_IPS {
            return Err(ContractError::Limit);
        }
        selected(ids, interface.ips)?;
        for (n, id) in interface.ips.iter().enumerate() {
            uuid(id)?;
            if interface.ips.iter().take(n).any(|seen| seen == id)
                || interfaces
                    .iter()
                    .take(index)
                    .any(|other| other.ips.contains(id))
            {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn result(s: Subject<'_>, op: &str, v3: bool, data: &Value) -> Result<()> {
    let rows = match op {
        "AddServerPrivateNetwork" => core::slice::from_ref(data),
        "ListServerPrivateNetworks" => data.required("server_private_networks")?.array()?,
        "SetServerPrivateNetworks" => {
            let rows = data.required("server_private_networks")?.array()?;
            let expected = if v3 {
                map(s)?.len()
            } else {
                array(s, "private_network_ids", MAX_NETWORKS)?.len()
            };
            if rows.len() != expected {
                return Err(ContractError::Scope);
            }
            rows
        }
        _ => return Err(ContractError::Route),
    };
    if rows.len() > 100 {
        return Err(ContractError::Limit);
    }
    // v1 describes 'id' as a network ID, v3 as a mapping ID.
    if v3 {
        response::unique(rows, 100)?;
    }
    let mut budget = MAX_IPS * MAX_NETWORKS;
    for (index, row) in rows.iter().enumerate() {
        parent(s, row)?;
        equal(row.required("project_id")?, project(s)?)?;
        for key in ["id", "server_id", NETWORK] {
            row.required(key)?.with_text(uuid)??;
        }
        if let Some(expected) = s.get(NETWORK) {
            echo(row.required(NETWORK)?, expected)?;
        }
        let attached = row.required("status")?.with_text(|v| {
            label(v, 64)?;
            Ok::<_, ContractError>(v == "attached")
        })??;
        response::times(row)?;
        if let Some(vlan) = row.get("vlan")?.filter(|v| v.kind() != Json::Null)
            && !(1..=4094).contains(&vlan.unsigned()?)
        {
            return Err(ContractError::Value);
        }
        let ips = addresses(row)?;
        budget = budget.checked_sub(ips.len()).ok_or(ContractError::Limit)?;
        if !v3 && row.get(IPAM)?.is_some() {
            return Err(ContractError::Route);
        }
        unique_strings(ips, MAX_IPS, uuid)?;
        membership(s, op, v3, row, attached, ips)?;
        distinct(row, rows.iter().take(index), ips)?;
    }
    Ok(())
}

fn addresses(row: &Value) -> Result<&[Value]> {
    match row.get(IPAM)? {
        Some(value) => Ok(value.array()?),
        None => Ok(&[]),
    }
}

fn distinct<'a>(
    row: &Value,
    previous: impl Iterator<Item = &'a Value>,
    ips: &[Value],
) -> Result<()> {
    let mut count = 1_usize;
    for other in previous {
        if same(row.required("server_id")?, other.required("server_id")?)? {
            count = count.checked_add(1).ok_or(ContractError::Limit)?;
            if count > MAX_NETWORKS {
                return Err(ContractError::Limit);
            }
            if same(row.required(NETWORK)?, other.required(NETWORK)?)? {
                return Err(ContractError::Duplicate);
            }
            if let (Some(a), Some(b)) = (row.get("vlan")?, other.get("vlan")?)
                && a.kind() != Json::Null
                && b.kind() != Json::Null
                && a.unsigned()? == b.unsigned()?
            {
                return Err(ContractError::Duplicate);
            }
        }
        for seen in addresses(other)? {
            for id in ips {
                if same(seen, id)? {
                    return Err(ContractError::Duplicate);
                }
            }
        }
    }
    Ok(())
}

fn membership(
    s: Subject<'_>,
    op: &str,
    v3: bool,
    row: &Value,
    attached: bool,
    ips: &[Value],
) -> Result<()> {
    let expected = match op {
        "ListServerPrivateNetworks" => {
            if let Some(Part::Array(filter)) = s.query(IPAM)
                && !matches_any(ips, filter)
            {
                return Err(ContractError::Scope);
            }
            return Ok(());
        }
        "AddServerPrivateNetwork" => array(s, IPAM, MAX_IPS)?,
        "SetServerPrivateNetworks" if v3 => {
            let network = row.required(NETWORK)?;
            let Some((_, Part::Array(ids))) =
                map(s)?.iter().find(|(id, _)| equal(network, id).is_ok())
            else {
                return Err(ContractError::Scope);
            };
            ids.as_slice()
        }
        "SetServerPrivateNetworks" => {
            let ids = array(s, "private_network_ids", MAX_NETWORKS)?;
            let network = row.required(NETWORK)?;
            if !ids.iter().any(|id| echo(network, id).is_ok()) {
                return Err(ContractError::Scope);
            }
            return Ok(());
        }
        _ => return Err(ContractError::Route),
    };
    if !expected.is_empty()
        && ((attached && ips.len() != expected.len())
            || ips
                .iter()
                .any(|ip| !expected.iter().any(|part| echo(ip, part).is_ok())))
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}
