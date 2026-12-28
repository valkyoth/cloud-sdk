//! Traffic endpoints, membership and active health probes.
use super::*;

pub(super) fn servers(items: &[Part<'_>], allow_clear: bool) -> Result<()> {
    if !allow_clear && items.is_empty() {
        return Err(ContractError::Missing);
    }
    for (i, item) in items.iter().enumerate() {
        let ip = syntax::address(item.text()?)?.to_canonical();
        if ip.is_unspecified() || ip.is_multicast() || ip.is_loopback() {
            return Err(ContractError::Value);
        }
        // Equivalent IPv6 spellings must not create two pool entries.
        for other in prior(items, i)? {
            if ip == syntax::address(other.text()?)?.to_canonical() {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

pub(super) fn frontend(f: Fields<'_>) -> Result<()> {
    syntax::port(f.need("inbound_port")?.integer()?)?;
    if let Some(value) = f.get("timeout_client") {
        millis(value)?;
    }
    if f.get("certificate_id").is_some() && f.get("certificate_ids").is_some() {
        return Err(ContractError::Combination);
    }
    let mut tls = f.get("certificate_id").is_some();
    if f.get("certificate_ids").is_some() {
        let ids = f.list("certificate_ids")?;
        if !ids.is_empty() {
            unique_inputs(ids, uuid)?;
            tls = true;
        }
    }
    if f.on("enable_http3") && !tls {
        return Err(ContractError::Combination);
    }
    Ok(())
}

pub(super) fn backend(f: Fields<'_>, review: LbReview<'_>) -> Result<()> {
    syntax::port(f.need("forward_port")?.integer()?)?;
    let http = f.text("forward_protocol")? == "http";
    let cookie = f.optional("sticky_sessions_cookie_name")?;
    if f.text("sticky_sessions")? == "cookie" {
        if !http {
            return Err(ContractError::Combination);
        }
        token(cookie.ok_or(ContractError::Missing)?)?;
    } else if cookie.is_some() {
        return Err(ContractError::Combination);
    }
    if f.get("send_proxy_v2").is_some() && f.get("proxy_protocol").is_some() {
        return Err(ContractError::Combination);
    }
    if f.optional("proxy_protocol")? == Some("proxy_protocol_unknown") {
        return Err(ContractError::Value);
    }
    if f.on("ignore_ssl_server_verify") {
        if !f.on("ssl_bridging") {
            return Err(ContractError::Combination);
        }
        if !review.weaker_tls {
            return Err(ContractError::Intent);
        }
    }
    if let Some(host) = f.optional("host")? {
        syntax::header_host(host)?;
    }
    if let Some(host) = f.optional("failover_host")? {
        syntax::dns(host)?;
        if !http || !host.contains(".s3-website.") || !host.ends_with(".scw.cloud") {
            return Err(ContractError::Combination);
        }
    }
    for key in ["timeout_connect", "timeout_server", "timeout_tunnel"] {
        if let Some(timeout) = f.get(key) {
            millis(timeout)?;
        }
    }
    if let Some(timeout) = f.optional("timeout_queue")? {
        seconds(timeout)?;
    }
    for key in ["redispatch_attempt_count", "max_retries", "max_connections"] {
        if let Some(count) = f.get(key)
            && count.integer()? < 0
        {
            return Err(ContractError::Value);
        }
    }
    if f.get("health_check").is_some() {
        health(f.child("health_check")?)?;
        servers(f.list("server_ip")?, false)?;
    }
    Ok(())
}

pub(super) fn token(value: &str) -> Result<()> {
    limit(value.len(), 255)?;
    if value.is_empty()
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn millis(part: &Part<'_>) -> Result<()> {
    match part {
        Part::Double(n) if n.is_finite() && *n > 0.0 => Ok(()),
        _ => Err(ContractError::Value),
    }
}

pub(super) fn seconds(text: &str) -> Result<()> {
    let duration = crate::wire::scalar::Duration::parse(text)?;
    if duration.seconds() <= 0 && duration.nanos() <= 0 {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) const PROBES: [&str; 7] = [
    "tcp_config",
    "mysql_config",
    "pgsql_config",
    "ldap_config",
    "redis_config",
    "http_config",
    "https_config",
];

pub(super) fn health(f: Fields<'_>) -> Result<()> {
    syntax::port(f.need("port")?.integer()?)?;
    millis(f.need("check_delay")?)?;
    millis(f.need("check_timeout")?)?;
    if f.need("check_max_retries")?.integer()? < 1 {
        return Err(ContractError::Value);
    }
    if let Some(delay) = f.optional("transient_check_delay")? {
        seconds(delay)?;
    }
    let mut selected = PROBES.into_iter().filter(|k| f.get(k).is_some());
    let kind = selected.next().ok_or(ContractError::Missing)?;
    if selected.next().is_some() {
        return Err(ContractError::Combination);
    }
    let config = f.child(kind)?;
    match kind {
        "http_config" | "https_config" => {
            syntax::path(config.text("uri")?)?;
            let method = config.text("method")?;
            syntax::method(method)?;
            // Never arrange a periodically replayed state-changing request.
            if !matches!(method, "GET" | "HEAD" | "OPTIONS") {
                return Err(ContractError::Value);
            }
            if let Some(host) = config.optional("host_header")? {
                syntax::header_host(host)?;
            }
            if let Some(host) = config.optional("sni")? {
                syntax::dns(host)?;
            }
            if let Some(code) = config.get("code")
                && !(100..=599).contains(&code.integer()?)
            {
                return Err(ContractError::Value);
            }
        }
        "mysql_config" | "pgsql_config" => token(config.text("user")?)?,
        _ => {}
    }
    Ok(())
}
