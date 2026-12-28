use super::*;
use core::net::IpAddr;

pub(super) fn validate(s: Subject<'_>, spec: &Spec, action: &str) -> Result<()> {
    for pair in s.fields {
        let field = pair.field.name;
        match pair.field.location {
            Location::Path => match field {
                "key" => {
                    let k = pair.part.text()?;
                    key(k)?;
                    // A generic key must not silently select the dedicated cloud-init RPC.
                    if k == "cloud-init"
                        && spec.version == ApiVersion::V2Alpha1
                        && spec.method != Method::Delete
                    {
                        return Err(ContractError::Route);
                    }
                }
                "ip" if pair.part.text()?.parse::<IpAddr>().is_ok() => {}
                _ => id(pair.part.text()?)?,
            },
            Location::Query => match &pair.part {
                Part::Array(items) => {
                    if items.len() > 512 {
                        return Err(ContractError::Limit);
                    }
                    for (n, item) in items.iter().enumerate() {
                        let value = item.text()?;
                        if items.iter().take(n).any(|p| p.text() == Ok(value)) {
                            return Err(ContractError::Duplicate);
                        }
                        match field {
                            "mac_addresses" => network::mac(value)?,
                            "tags" if spec.version == ApiVersion::V1 && value.contains(',') => {
                                return Err(ContractError::Value);
                            }
                            "tags" | "server_tags" => name(value)?,
                            _ if field.ends_with("_ids")
                                || field == "servers"
                                || field == "private_networks" =>
                            {
                                id(value)?
                            }
                            _ => name(value)?,
                        }
                    }
                }
                Part::Text(value) => filter(field, value, action)?,
                _ => {}
            },
            _ => {}
        }
    }
    if s.query("private_network").is_some() && s.query("private_networks").is_some() {
        return Err(ContractError::Combination);
    }
    Ok(())
}

fn filter(field: &str, value: &str, action: &str) -> Result<()> {
    match field {
        "page_token" => {
            if value.is_empty() || value.contains(char::is_control) || value.len() > 4096 {
                return Err(ContractError::Value);
            }
            Ok(())
        }
        "server" | "private_network" => id(value),
        _ if field.ends_with("_id") => id(value),
        "with_ip" | "private_ip" => value
            .parse::<IpAddr>()
            .map(|_| ())
            .map_err(|_| ContractError::Value),
        "private_nic_mac_address" => network::mac(value),
        "type" if action == "ListIps" && !matches!(value, "routed_ipv4" | "routed_ipv6") => {
            Err(ContractError::Value)
        }
        "arch" if action == "ListImages" && !matches!(value, "arm" | "arm64" | "x86_64") => {
            Err(ContractError::Value)
        }
        _ => name(value),
    }
}
