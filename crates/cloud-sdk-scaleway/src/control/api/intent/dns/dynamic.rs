//! Dynamic configuration is inert request data. Only Scaleway can evaluate
//! the submitted policy. Neither records nor responses choose SDK targets.
use super::*;
use cloud_sdk::transport::RequestTarget;

const TYPES: [&str; 4] = [
    "http_service_config",
    "view_config",
    "weighted_config",
    "geo_ip_config",
];

fn url(value: &str) -> Result<()> {
    bounded(value, 2048)?;
    let rest = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
        .ok_or(ContractError::Value)?;
    let end = rest.find('/').unwrap_or(rest.len());
    let host = rest.get(..end).ok_or(ContractError::Value)?;
    let path = rest.get(end..).ok_or(ContractError::Value)?;
    names::domain(host)?;
    RequestTarget::new(if path.is_empty() { "/" } else { path })
        .map_err(|_| ContractError::Value)?;
    Ok(())
}

fn code(text: &str) -> Result<()> {
    if text.len() != 2 || !text.bytes().all(|c| c.is_ascii_alphabetic()) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn address(kind: &str, value: &str) -> Result<()> {
    if !matches!(kind, "A" | "AAAA") {
        return Err(ContractError::Combination);
    }
    records::data(kind, value)
}

fn geo(fields: Fields<'_>, kind: &str) -> Result<()> {
    records::data(kind, fields.text("default")?)?;
    let items = fields.list("matches")?;
    nonempty(items.len(), 64)?;
    for item in items {
        let rule = Fields::object(item)?;
        records::data(kind, rule.text("data")?)?;
        if !rule.has("countries") && !rule.has("continents") {
            return Err(ContractError::Missing);
        }
        for key in ["countries", "continents"] {
            if rule.has(key) {
                distinct(rule.list(key)?, 256, code)?;
            }
        }
    }
    Ok(())
}

pub(super) fn input(record: Fields<'_>, kind: &str, r: &DnsReview<'_>) -> Result<()> {
    for name in TYPES {
        if !record.has(name) {
            continue;
        }
        let config = record.child(name)?;
        match name {
            "http_service_config" => {
                consent(r.probes)?;
                url(config.text("url")?)?;
                let ips = config.list("ips")?;
                names::ips(ips)?;
                for ip in ips {
                    address(kind, ip.text()?)?;
                }
                for field in ["must_contain", "user_agent"] {
                    if let Some(value) = config.optional(field)? {
                        bounded(value, 1024)?;
                    }
                }
            }
            "view_config" => {
                if !matches!(kind, "A" | "AAAA" | "CNAME" | "TXT") {
                    return Err(ContractError::Combination);
                }
                let views = config.list("views")?;
                nonempty(views.len(), 128)?;
                for (i, item) in views.iter().enumerate() {
                    let view = Fields::object(item)?;
                    let subnet = view.text("subnet")?;
                    names::subnet(subnet)?;
                    records::data(kind, view.text("data")?)?;
                    for old in prior(views, i)? {
                        if Fields::object(old)?.text("subnet")? == subnet {
                            return Err(ContractError::Duplicate);
                        }
                    }
                }
            }
            "weighted_config" => {
                consent(r.extended)?;
                let items = config.list("weighted_ips")?;
                nonempty(items.len(), 128)?;
                for entry in items {
                    let value = Fields::object(entry)?;
                    address(kind, value.text("ip")?)?;
                    if value.number("weight")? == 0 {
                        return Err(ContractError::Value);
                    }
                }
            }
            "geo_ip_config" => {
                consent(r.extended)?;
                geo(config, kind)?;
            }
            _ => return Err(ContractError::Route),
        }
    }
    Ok(())
}

pub(super) fn output(record: &Value, kind: &str) -> Result<()> {
    for name in TYPES {
        let Some(config) = present(record, name)? else {
            continue;
        };
        match name {
            "http_service_config" => {
                checked(config.required("url")?, url)?;
                let ips = config.required("ips")?.array()?;
                nonempty(ips.len(), 32)?;
                names::observed_ips(ips, None)?;
                for ip in ips {
                    ip.with_text(|v| address(kind, v))??;
                }
                for key in ["user_agent", "must_contain"] {
                    if let Some(value) = present(config, key)? {
                        limit(value.with_text(str::len)?, 1024)?;
                    }
                }
            }
            "view_config" => {
                let views = config.required("views")?.array()?;
                nonempty(views.len(), 128)?;
                for view in views {
                    checked(view.required("subnet")?, names::subnet)?;
                    view.required("data")?
                        .with_text(|v| records::data(kind, v))??;
                }
            }
            "weighted_config" => {
                let items = config.required("weighted_ips")?.array()?;
                nonempty(items.len(), 128)?;
                for item in items {
                    item.required("ip")?.with_text(|v| address(kind, v))??;
                    if item.required("weight")?.unsigned()? == 0 {
                        return Err(ContractError::Value);
                    }
                }
            }
            "geo_ip_config" => {
                config
                    .required("default")?
                    .with_text(|v| records::data(kind, v))??;
                let items = config.required("matches")?.array()?;
                nonempty(items.len(), 64)?;
                for item in items {
                    item.required("data")?
                        .with_text(|v| records::data(kind, v))??;
                    for key in ["countries", "continents"] {
                        if let Some(list) = item.get(key)? {
                            let values = list.array()?;
                            limit(values.len(), 256)?;
                            for value in values {
                                checked(value, code)?;
                            }
                        }
                    }
                }
            }
            _ => return Err(ContractError::Route),
        }
    }
    Ok(())
}
