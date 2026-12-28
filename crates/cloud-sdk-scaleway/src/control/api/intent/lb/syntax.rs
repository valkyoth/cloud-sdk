//! Syntax checks only. No observation here can become a transport destination.
use super::*;
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme, RequestTarget};

pub(super) fn label(value: &str) -> Result<()> {
    limit(value.len(), 255)?;
    if value.trim().is_empty() || value.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn port(value: i128) -> Result<()> {
    if !(1..=65535).contains(&value) {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn address(text: &str) -> Result<IpAddr> {
    text.parse().map_err(|_| ContractError::Value)
}

pub(super) fn ip(text: &str) -> Result<()> {
    address(text).map(|_| ())
}

pub(super) fn subnet(text: &str) -> Result<()> {
    let Some((host, bits)) = text.split_once('/') else {
        return ip(text);
    };
    let max = if address(host)?.is_ipv4() { 32 } else { 128 };
    if crate::wire::scalar::parse_u32(bits)? > max {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn dns(text: &str) -> Result<()> {
    limit(text.len(), 253)?;
    for part in text.split('.') {
        if part.is_empty()
            || part.len() > 63
            || part.starts_with('-')
            || part.ends_with('-')
            || !part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        {
            return Err(ContractError::Value);
        }
    }
    Ok(())
}

pub(super) fn domain(text: &str) -> Result<()> {
    dns(text.strip_prefix("*.").unwrap_or(text))
}

pub(super) fn header_host(text: &str) -> Result<()> {
    let (host, number) = match text.rsplit_once(':') {
        Some((host, number)) if !text.ends_with(']') => {
            if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
                return Err(ContractError::Value);
            }
            (
                host,
                number.parse::<u16>().map_err(|_| ContractError::Value)?,
            )
        }
        _ => (text, 443),
    };
    // Host header values, unlike transport identities, need not arrive in
    // lowercase. Normalize in bounded scratch space for validation only.
    let mut buffer = [0; 253];
    let bytes = buffer.get_mut(..host.len()).ok_or(ContractError::Limit)?;
    for (out, byte) in bytes.iter_mut().zip(host.bytes()) {
        *out = byte.to_ascii_lowercase();
    }
    let valid = core::str::from_utf8(bytes).is_ok_and(|lower| {
        EndpointIdentity::new(EndpointScheme::Https, lower, number, "/").is_ok()
    });
    cloud_sdk_sanitization::sanitize_bytes(bytes);
    if !valid {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn visible(text: &str) -> Result<()> {
    limit(text.len(), 2048)?;
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_graphic() && b != b'\\') {
        return Err(ContractError::Value);
    }
    for (i, c) in text.bytes().enumerate() {
        if c == b'%' {
            let pair = text
                .get(i..)
                .and_then(|tail| tail.get(1..3))
                .ok_or(ContractError::Value)?;
            if !pair.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(ContractError::Value);
            }
            let byte = u8::from_str_radix(pair, 16).map_err(|_| ContractError::Value)?;
            if byte.is_ascii_control() || matches!(byte, b'\\' | b'%') {
                return Err(ContractError::Value);
            }
        }
    }
    Ok(())
}

pub(super) fn path(text: &str) -> Result<()> {
    visible(text)?;
    if text.starts_with("//") || text.contains('#') {
        return Err(ContractError::Value);
    }
    RequestTarget::new(text)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

pub(super) fn method(text: &str) -> Result<()> {
    if text.is_empty()
        || text.len() > 32
        || !text.bytes().all(|b| b.is_ascii_uppercase() || b == b'-')
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn email(text: &str) -> Result<()> {
    label(text)?;
    let (local, domain) = text.split_once('@').ok_or(ContractError::Value)?;
    if local.is_empty()
        || local.len() > 64
        || local.contains("..")
        || local.starts_with('.')
        || local.ends_with('.')
        || !local
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^_{}|~".contains(&c))
    {
        return Err(ContractError::Value);
    }
    dns(domain)
}

pub(super) fn webhook(text: &str) -> Result<()> {
    visible(text)?;
    let rest = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .ok_or(ContractError::Value)?;
    let authority = rest.split(['/', '?']).next().ok_or(ContractError::Value)?;
    header_host(authority)?;
    if rest.contains('#') {
        return Err(ContractError::Value);
    }
    Ok(())
}

pub(super) fn redirect(target: &str, scheme: bool) -> Result<()> {
    visible(target)?;
    if scheme {
        let mut bytes = target.bytes();
        if !bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
            || !bytes.all(|b| b.is_ascii_alphanumeric() || b"+.-".contains(&b))
        {
            return Err(ContractError::Value);
        }
        return Ok(());
    }
    let rest = ["https://", "http://", "{{scheme}}://"]
        .iter()
        .find_map(|prefix| target.strip_prefix(prefix))
        .ok_or(ContractError::Value)?;
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .ok_or(ContractError::Value)?;
    if authority != "{{host}}" {
        header_host(authority)?;
    }
    let mut remaining = rest;
    while let Some((before, after)) = remaining.split_once("{{") {
        let (tag, tail) = after.split_once("}}").ok_or(ContractError::Value)?;
        if before.contains(['{', '}']) || !matches!(tag, "host" | "query" | "path" | "scheme") {
            return Err(ContractError::Value);
        }
        remaining = tail;
    }
    if remaining.contains(['{', '}']) {
        return Err(ContractError::Value);
    }
    Ok(())
}
