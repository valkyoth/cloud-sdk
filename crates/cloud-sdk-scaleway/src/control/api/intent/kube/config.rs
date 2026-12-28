use super::*;
use crate::endpoint::ReturnedUrl;

pub(super) fn https(value: &str) -> Result<()> {
    string(value)?;
    if value.contains(['?', '#', '@']) {
        return Err(ContractError::Value);
    }
    // A provider can spell out the default port; ReturnedUrl needs the
    // canonical authority. This check grants no authority to follow the URL.
    let authority = value
        .strip_prefix("https://")
        .ok_or(ContractError::Value)?
        .split('/')
        .next()
        .ok_or(ContractError::Value)?;
    if let Some(host) = authority.strip_suffix(":443") {
        if host.contains(':') {
            return Err(ContractError::Value);
        }
        let (base, path) = value.split_once(":443").ok_or(ContractError::Value)?;
        ReturnedUrl::new(base).map_err(|_| ContractError::Value)?;
        if !path.is_empty() {
            cloud_sdk::transport::RequestTarget::new(path).map_err(|_| ContractError::Value)?;
        }
    } else {
        ReturnedUrl::new(value).map_err(|_| ContractError::Value)?;
    }
    Ok(())
}

fn threshold(value: f32) -> Result<()> {
    if !(0.0..=1.0).contains(&value) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn delay(mut value: &str) -> Result<()> {
    string(value)?;
    bounded(value, 64)?;
    if value == "0" {
        return Ok(());
    }
    while !value.is_empty() {
        let count = value.bytes().take_while(u8::is_ascii_digit).count();
        let (seconds, mut rest) = value.split_at(count);
        seconds.parse::<u32>().map_err(|_| ContractError::Value)?;
        if let Some(after_point) = rest.strip_prefix('.') {
            let digits = after_point.bytes().take_while(u8::is_ascii_digit).count();
            if !(1..=9).contains(&digits) {
                return Err(ContractError::Value);
            }
            rest = after_point.split_at(digits).1;
        }
        value = ["ms", "us", "ns", "h", "m", "s"]
            .iter()
            .find_map(|unit| rest.strip_prefix(unit))
            .ok_or(ContractError::Value)?;
    }
    Ok(())
}

fn scale(s: Subject<'_>) -> Result<()> {
    if let Some(level) = s.get("log_level")
        && !(0..=4).contains(&level.integer()?)
    {
        return Err(ContractError::Value);
    }
    if let Some(Part::Float(v)) = s.get("scale_down_utilization_threshold") {
        threshold(*v)?;
    }
    for key in ["scale_down_delay_after_add", "scale_down_unneeded_time"] {
        if let Some(v) = text(s, key)? {
            delay(v)?;
        }
    }
    if text(s, "estimator")? == Some("unknown_estimator")
        || text(s, "expander")? == Some("unknown_expander")
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn oidc(s: Subject<'_>, create: bool) -> Result<()> {
    if create && (s.get("issuer_url").is_none() || s.get("client_id").is_none()) {
        return Err(ContractError::Missing);
    }
    if let Some(issuer) = text(s, "issuer_url")? {
        https(issuer)?;
    }
    for key in ["username_prefix", "groups_prefix"] {
        if let Some(value) = text(s, key)?
            && value.starts_with("system:")
        {
            return Err(ContractError::Value);
        }
    }
    if let Some(Part::Array(items)) = s.get("required_claim") {
        for (i, p) in items.iter().enumerate() {
            let (claim, value) = p.text()?.split_once('=').ok_or(ContractError::Value)?;
            string(claim)?;
            string(value)?;
            if items.iter().take(i).any(|p| {
                p.text()
                    .ok()
                    .and_then(|v| v.split_once('='))
                    .is_some_and(|(k, _)| k == claim)
            }) {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, r: &KubeReview<'_>, create: bool) -> Result<()> {
    if [
        "feature_gates",
        "admission_plugins",
        "open_id_connect_config",
        "apiserver_cert_sans",
        "auto_upgrade",
        "autoscaler_config",
    ]
    .iter()
    .any(|k| s.get(k).is_some())
        && !r.control
    {
        return Err(ContractError::Intent);
    }
    if let Some(p) = s.get("autoscaler_config") {
        scale(object(s, p)?)?;
    }
    if let Some(p) = s.get("open_id_connect_config") {
        oidc(object(s, p)?, create)?;
    }
    if let Some(p) = s.get("auto_upgrade") {
        let config = object(s, p)?;
        if create && config.get("enable").is_none() {
            return Err(ContractError::Missing);
        }
        if let Some(w) = config.get("maintenance_window") {
            let window = object(s, w)?;
            if window.get("day").is_none() || window.get("start_hour").is_none() {
                return Err(ContractError::Missing);
            }
            if number(window, "start_hour")?.is_some_and(|hour| hour >= 24) {
                return Err(ContractError::Value);
            }
        }
    }
    if let Some(Part::Array(items)) = s.get("apiserver_cert_sans") {
        for p in items {
            san(p.text()?)?;
        }
    }
    Ok(())
}

fn san(value: &str) -> Result<()> {
    if value.parse::<core::net::IpAddr>().is_ok() {
        return Ok(());
    }
    settings::dns(value.strip_prefix("*.").unwrap_or(value))
}

pub(super) fn members(
    s: Subject<'_>,
    item: &Value,
    key: &str,
    check: fn(&str) -> Result<()>,
) -> Result<()> {
    let Some(list) = item.get(key)? else {
        return if s.get(key).is_none() {
            Ok(())
        } else {
            Err(ContractError::Missing)
        };
    };
    let list = list.array()?;
    if list.len() > 256 {
        return Err(ContractError::Limit);
    }
    for v in list {
        v.with_text(check)??;
    }
    if let Some(Part::Array(values)) = s.get(key)
        && (values.len() != list.len()
            || !values
                .iter()
                .all(|p| list.iter().any(|v| echo(v, p).is_ok())))
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, item: &Value) -> Result<()> {
    members(s, item, "tags", string)?;
    selected(s, "description", item, "description")?;
    members(s, item, "apiserver_cert_sans", san)?;
    for key in ["feature_gates", "admission_plugins"] {
        members(s, item, key, string)?;
    }
    if let Some(scale) = item.get("autoscaler_config")? {
        if let Some(level) = scale.get("log_level")?
            && !(0..=4).contains(&level.signed()?)
        {
            return Err(ContractError::Value);
        }
        if let Some(value) = scale.get("scale_down_utilization_threshold")? {
            threshold(
                value
                    .with_number(|v| v.parse::<f32>())?
                    .map_err(|_| ContractError::Value)?,
            )?;
        }
        for key in ["scale_down_delay_after_add", "scale_down_unneeded_time"] {
            if let Some(v) = scale.get(key)? {
                v.with_text(delay)??;
            }
        }
        if let Some(p) = s.get("autoscaler_config") {
            let config = object(s, p)?;
            for entry in config.fields {
                let key = entry.field.name;
                if let Part::Float(expected) = &entry.part {
                    let value = scale
                        .required(key)?
                        .with_number(|v| v.parse::<f32>())?
                        .map_err(|_| ContractError::Value)?;
                    if value.to_bits() != expected.to_bits() {
                        return Err(ContractError::Scope);
                    }
                } else {
                    selected(config, key, scale, key)?;
                }
            }
        }
    } else if s.get("autoscaler_config").is_some() {
        return Err(ContractError::Missing);
    }
    if let Some(identity) = item.get("open_id_connect_config")? {
        if let Some(issuer) = identity.get("issuer_url")? {
            issuer.with_text(|v| if v.is_empty() { Ok(()) } else { https(v) })??;
        }
        if let Some(p) = s.get("open_id_connect_config") {
            let config = object(s, p)?;
            for key in [
                "issuer_url",
                "client_id",
                "username_claim",
                "username_prefix",
                "groups_prefix",
            ] {
                selected(config, key, identity, key)?;
            }
            members(config, identity, "groups_claim", string)?;
            members(config, identity, "required_claim", string)?;
        }
    } else if s.get("open_id_connect_config").is_some() {
        return Err(ContractError::Missing);
    }
    if let Some(auto) = item.get("auto_upgrade")? {
        let config = s.get("auto_upgrade").map(|p| object(s, p)).transpose()?;
        if let Some(config) = config {
            selected(config, "enable", auto, "enabled")?;
        }
        let window = config.and_then(|c| c.get("maintenance_window"));
        if let Some(returned) = auto.get("maintenance_window")? {
            if returned.required("start_hour")?.unsigned()? > 23 {
                return Err(ContractError::Value);
            }
            if let Some(p) = window {
                let w = object(s, p)?;
                selected(w, "start_hour", returned, "start_hour")?;
                selected(w, "day", returned, "day")?;
            }
        } else if window.is_some() {
            return Err(ContractError::Missing);
        }
    } else if s.get("auto_upgrade").is_some() {
        return Err(ContractError::Missing);
    }
    Ok(())
}
